# Experimental live HTML target

Use Linux, stable Rust, Python 3.12, Playwright, Chromium and a Forma
bundle built from this checkout with MuJoCo 4.1.0 on both hosts.
The bundle must include bin/forma-service, runtime, manifest.json and MuJoCo notices.
Use trusted projects and runtimes only. Native preflight runs the simulated task.

    cargo build --locked -p forma-core --example html_manifest
    export VALIDATOR="$PWD/target/debug/examples/html_manifest"
    python scripts/html/build.py --validator "$VALIDATOR" --bundle "$BUNDLE" --output cell.html fixtures/indexing-cell fixtures/runtime-slide
    python scripts/html/verify.py "$BUNDLE" "$VALIDATOR" "$CHROMIUM" out
    python scripts/html/contact_probe.py

Set BUNDLE to the installed bundle root and CHROMIUM to a browser executable.
The final probe requires Python mujoco 4.1.0. Open the generated file directly
in Chromium. Select a machine, run, pause, resume or reset. The blocked case
is created by verify.py from the indexing cell in scripts/test-execution.mjs.

The experimental v1 manifest covers live v1 machine packages with a pinned
configuration, task, MJCF, explicit timestep and declared assets. It hashes a
sorted map of relative paths to SHA-256 digests. Neutral coordinates are in
declared units. Time is in simulation seconds. There is no stochastic seed or
recording. Browser glue depends on this bundle's module layout. The viewer is
an axis monitor. No general scene renderer, agent mode or installed CLI yet.

Verification builds twice, rejects missing models, runs offline at 390x844,
checks pause and reset, and compares receipts, time and final positions.
The parity test deliberately exits nonzero after writing evidence when any
position differs by 0.2 declared units or more. The original 3.3.7 native and
4.1.0 WASM engines differed by 0.47848 mm under sustained contact. With both
on 4.1.0 the feed settles at 10.48304 mm in both runs. Both fault after
indexing and suppress return. The independent Python probe checks steady
contact only.

## Resume a native dwell offline (#166)

Use a Linux bundle built from this revision. The existing exporter packages
one live simulation when given a one-based action number. For example,

```sh
python scripts/html/build.py --bundle "$BUNDLE" --pause-in-action 2 \
  --output Forma-Resume.html fixtures/indexing-cell
```

The Rust process runs to the midpoint of the requested action's first
sustained dwell and waits while the exporter writes the file. Opening the
file via `file://` needs only Chromium. Check the paused tick and receipt,
then press **Resume**. **Reopen save** restores the same boundary. Select
**Transfer** and apply −5 N before resuming to hold the carriage short of
its target. This changes a real MuJoCo input. The controller must withhold
both the transfer and return receipts.

Supported boundaries are ticks inside a later simulated position move's
dwell (at least two timesteps), after one or more completed actions, with
no active contacts. Requests outside this scope fail explicitly. Interactive,
factory, regulated contact and hardware sessions are excluded. The example
has no random input or inventory. To attach a guided journal, see
[portable jobs](#portable-jobs-167) and [guided recovery](../../docs/guided.md#open-the-interrupted-turn-offline).

The live manifest pins project files, runtime modules and the serialized
`forma.portable-job` v1 checkpoint with `forma.execution.dwell` v2 state. Rust restores completed receipts,
control interpolation, action/timeout clocks and dwell onset into a newly
validated task. The browser installs MuJoCo 4.1.0's full integration state,
derives the visual frame without a step and reinstalls the solver warm start.
Module and asset hashes detect mismatches within a trusted export. They do
not authenticate arbitrary HTML. Open files only from trusted sources.

### Reproduce from source

Use Linux x86-64, Rust stable with wasm32-unknown-unknown, wasm-bindgen-cli
0.2.108, Node 22 and Python 3.12. In a fresh virtual environment run

```sh
python -m pip install mujoco-core==4.1.0 playwright
python -m playwright install chromium
mkdir -p target/mujoco
export MUJOCO_DYNAMIC_LINK_DIR="$PWD/target/mujoco"
export LD_LIBRARY_PATH="$MUJOCO_DYNAMIC_LINK_DIR:${LD_LIBRARY_PATH:-}"
lib=$(python -c 'from importlib.metadata import distribution; print(distribution("mujoco-core").locate_file("mujoco/libmujoco.so.4.1.0"))')
ln -sf "$lib" target/mujoco/libmujoco.so.4.1.0
ln -sf "$lib" target/mujoco/libmujoco.so
cargo build --locked -p forma-service --features mujoco
bash scripts/build-browser.sh
npm ci --prefix bindings/browser --ignore-scripts
python scripts/html/verify_resume.py both target/handoff
```

The verifier records an uninterrupted native reference, writes a separate
paused HTML, sends SIGKILL, waits for termination and removes the staged
machine. Use `capture` and `verify` instead of `both` to split the hosts.
The receiving test harness reads reference.json outside the page and places
only Forma-Resume.html in a clean directory with a fresh browser profile
and networking disabled. The page uses no Python, local service or sidecar.
The test requires exact tick, action sequence, counts and status, time and
dwell differences below 1e-8 s and position differences below 0.2 mm or
degrees. It also checks a changed load, altered model, damaged checkpoint,
inconsistent tick and incompatible runtime. See resume-results.json for
the file hash, restore latency and observations. The local trial restored
tick 934 in 0.93 s (12,712,157 bytes, Chromium 131 on Linux), confirmed
transfer at tick 959 and finished at tick 1699. The loaded run stopped at
65 mm with only the original index receipt. Sizes and latency vary by build.

## Portable jobs (#167)

A portable job pairs a guided turn with one explicitly selected machine task.
The example attaches the indexing cell to the three-part assembly exercise.
The CAD design does not generate this machine or its motion. Both travel
under one job ID and revision. Simulation-only exports omit the guided turn.

Use the same bundle and dependencies as above. For a current job, replace
the example journal with the JSON written by `forma-service guided run`.

```sh
python scripts/html/build.py --bundle "$BUNDLE" --pause-in-action 2 \
  --guided evidence/guided-assembly/failed.json --output original.html fixtures/indexing-cell
```

Open original.html offline. The example has one attempt left for the spacer.
Expand the instructions and submit the following correction with **Validate
and continue**. Rust checks the answer inside WASM. The next task is the cap.

```json
{"material":"aluminum","dimensions_mm":{"width":60,"height":40,"thickness":12}}
```

Press **Advance 20 ms**, then **Save updated HTML**. Open the r1 download
on another device. Advance three more times and save r2. Use the newest
download for subsequent work. **Reopen save** returns to the file you
opened. Files never update each other and browser storage is unnecessary.
A new save includes one checkpoint, the same runtime and project files,
and one additional ancestor digest. Unsaved editor text is excluded.
The viewer supports inspection, manual answers, simulation and saving
with no model. Keep credentials and private notes out of briefs and answers.

Return the latest download to the native host. Set COPY to its path.
Use the same destination for subsequent imports to enforce lineage.

```sh
service="$BUNDLE/bin/forma-service"
"$service" job import "$COPY" job.json
"$service" job show job.json
"$service" job run job.json 8080 qwen-local 90
"$service" job simulate job.json
"$service" job show job.json
```

Only `job run` contacts a model. It accepts a loopback port, model, optional
timeout in seconds and optional maximum calls for this invocation. A missing
listener leaves the checkpoint unchanged. Once dispatched, interruptions
and timeouts consume attempts under the guided policy. A completed turn
requires zero calls. Simulation can finish independently with `job simulate`.
Import reads the inert JSON payload, verifies assets and runtime pins,
replays guided decisions and restores the MuJoCo integration vector without
executing HTML scripts. Only open trusted HTML. Digests detect mismatches
and divergent history, and do not authenticate the file's author.

An older revision or a sibling cannot overwrite the latest native job.
To keep both, import to a fresh destination with a new job ID. The fork
retains the original guided IDs and history.

```sh
"$service" job import original.html alternate.json --fork
```

### Round-trip verification

After the source build above, run the following from the repository root.

```sh
python scripts/html/verify_roundtrip.py target/roundtrip
```

CI uses a recorded final model answer on loopback. For local inference add
`--port 8080 --model qwen-local` with an OpenAI-compatible local server.
Optionally pass `--trace DIR` containing the failed and restored journals
from the guided assembly test. The verifier kills the paused native owner,
removes the project copy, launches fresh offline Chromium processes and
checks both the guided and physics results against native references. It
also tests a missing listener, damaged inputs, obsolete revisions, siblings,
forks, repeated saves, and a completed browser cycle. Results and standalone
copies go in the output directory. Tested on Linux x86-64 Chromium with
390 × 844 touch emulation. Physical phones, Safari and Firefox are untested.

## Generate physics from guided CAD

Build the MuJoCo-enabled service and browser runtime as above. The example
uses [the four-part housing](../../docs/guided.md#solve-branching-assemblies-with-face-constraints).
Set BUNDLE to a runtime built from this revision. With a local OpenAI-compatible
model serving on port 8080, run these commands in a fresh output directory.

```sh
service=target/debug/forma-service
mkdir -p target/housing
"$service" guided start target/housing/source.json "$(cat evidence/guided-constraints/brief.txt)" 4
"$service" guided run target/housing/source.json 8080 qwen-local 90
"$service" guided assemble constraints target/housing/source.json target/housing/parts 8080 qwen-local
"$service" guided physics target/housing/source.json target/housing/parts target/housing/machine
"$service" execute target/housing/machine/machine-package.json target/housing/machine/task.json
python scripts/html/build.py --bundle "$BUNDLE" --pause-in-action 2 \
  --guided target/housing/source.json --output housing.html target/housing/machine
```

Open the HTML offline, drag to orbit and use **Download STEP** to extract
the verified assembly. **Resume** advances the simulation. **Save updated
HTML** pauses at the current tick and downloads another portable file.
Import that download using the [job commands](#portable-jobs-167).
The completed design requires no additional model calls.

### What comes from CAD

`guided physics` requires a new destination. It replays both journals,
rebuilds each constrained solid and checks the part and assembly STEP
bytes and pins. It emits the MJCF, configuration, machine package,
simulation task, original assembly STEP and a cad.json audit record.
The checkpoint requires the matching guided journal. No indexing-cell
project is involved.

Each part becomes a body fixed to the root, with one collision and inertia
box per disjoint material cell. The solver has already oriented the cells
in the assembly frame. Pockets and openings leave empty space. Millimetres
convert to metres. Nominal densities in kg/m³ are 2700 for aluminum,
7850 for steel, 8500 for brass and 1150 for nylon. Unknown materials fail
explicitly. The report records the centre of mass and moment of inertia
about the test axis. MuJoCo independently derives inertia from the boxes.

The test places the rigid assembly on an ideal vertical spindle through
the centre of the root stock. Its position servo uses the calculated
inertia to set a 40 rad/s natural frequency and 0.9 damping ratio. It
turns to −60°, 0°, 75° and 0° at a commanded 60°/s with a 200 ms dwell.
This is a prescribed inspection test for orthogonal constrained solids.
It does not infer movable joints, estimate mounting strength, simulate
fastener failure or import arbitrary third-party STEP files.

### Verify the round trip

Use the same build as the portable job verifier with Python mujoco 4.1.0
installed. CI checks the committed housing journals and STEP inputs.
Add `--step` with the optional OCP bindings to measure volume and inertia
independently from the combined STEP. To check a newly generated housing
with the same four-part layout, also provide `--source target/housing/source.json
--parts target/housing/parts`.

```sh
python scripts/html/verify_cad.py target/cad-roundtrip
```

The test compares the MuJoCo mass matrix, part masses and centre of mass
with Rust. It rejects swapped geometry and an unrelated guided run, kills
the paused process, removes the staged machine, and reopens standalone
files in fresh offline Chromium sessions with touch emulation. It requires
identical receipts and final feedback after native reimport. A separate
0.1 N·m load changes the angle and prevents the inspection receipt.

## Ten-carton verification (#124)

The [historical audit](../../docs/physical-baseline.md) covers the separate
one-carton experiment and its nine virtual bypasses. The [protocol](../../docs/physical-protocol.md)
records the comparison rules for both experiments.

Run the headless suite from the repository root with the installed MuJoCo
service and the same Python dependencies as verify_workcell.py. The shared
fixture imports Playwright, but this command launches no browser.

```sh
python scripts/html/verify_physical.py "$BUNDLE/bin/forma-service" dist/parity/physical
```

Each run starts a deterministic 2 ms MuJoCo world with ten free cartons,
independent pushers and one clearance option per lane. The paired fixture
uses 1.5 N forward thrust, up to 8 N braking and servo kv 12 so each carton
can coast clear of the face. These are simulation parameters, uncalibrated
against hardware. The original workcell keeps its original drive settings.

Rust requires 180 ms continuously inside the dock bounds (120–126 mm along
the stroke, within 3 mm of lane center, height 13–17 mm), travel of at least
90 mm, speed at most 5 mm/s, angular speed at most 0.1 rad/s, bed force at
least 0.70 N for the 80 g load and zero pusher contact force. The audit also
checks separation at receipt and at the final sample. Dispatch after the
dock is virtual. A held reservation records the last committed location.
Use measured coordinates to reconcile a stranded load.

The paired fixture pins each job's payload, contact participants, minimum
support and dwell in `transfer_contacts`. Its `dock` entry also pins the
slide, pusher, barrier geom, commanded stroke, rate and completion rule.
Rust cross-checks the compiled model on both hosts, including the free
carton, its fixed bed, the pusher face and the barrier lift. A retry needs a
fresh measured push. The transfer needs a positive gap between carton and
face throughout dwell. Earlier cartons must remain supported and clear
while other lanes run. The truck takes over after the dock handoff.
Legacy fixtures without `dock` retain their existing contact rules.

| Trial | Intervention | Expected physical receipts |
| --- | --- | --- |
| open | All barriers outside the stroke | 10 |
| clear | Move one barrier into the path | 10 after a measured stall and lift |
| jam | Limit that lift to 0.001 N | 9 after one unsuccessful retry |
| miss | Raise one pusher above its carton on the open line | 9 without a lift command |
| cancel | Interrupt the clear trial at 2400 ms | 9 with reconciliation required |

Repeat interventions on lanes 2 and 9. Each attempt has a 3.5 s budget.
The native execute option `--cancel-after-ms MS` accepts positive multiples
of the 20 ms host advance interval. Cancellation emits a terminal report
and exits 1. This tests controlled interruption, without crash recovery or
checkpoint restore. Each trial directory retains pinned inputs, the raw
report, stderr, `cartons.json` and `benchmark.json`. The suite compares the
input files against the open control, allowing only the indicated physical
change and derived hashes. The cancellation uses the same scene as recovery.
It also checks corrupted reports, invalid measurement records, weakened
action packages and substituted geometry with freshly computed hashes.

### Headless timing and WASM parity

For a source build, install the [browser prerequisites](../../docs/browser-runtime.md#build),
the native MuJoCo 4.1.0 library and Python 3.11+ with Playwright. Run from
the checkout root. These commands need no renderer or external workspace.

```sh
cargo build --locked --release -p forma-service --features mujoco
./scripts/build-browser.sh
npm ci --prefix bindings/browser
python scripts/html/verify_physical.py target/release/forma-service target/physical
node scripts/html/verify_physical_wasm.mjs target/physical
```

The shared execution workflow runs the debug service and saves the entire
`physical-transfer-evidence` artifact, including WASM snapshots. The installed
distribution workflow runs the packaged service and retains the corresponding
`physical/` directory. Each posts `benchmarks.md` to the job summary.
`benchmarks.json` includes the source revision, executable digest, run digests,
counts and costs. Compare like builds on the same hardware.

For a single headless trial, append `--benchmark-out NEW_FILE` to
`forma-service execute PACKAGE TASK`. It also works with `--cancel-after-ms`.
A completed, faulted or cancelled execution emits a separate record bound to
the exact bytes of stdout by SHA-256. Use a fresh path. Admission errors
produce no trial. See the [measurement protocol](../../docs/physical-protocol.md#measuring-the-paired-line)
for clock boundaries and verdicts.

## Physical truck dispatch

This separate extension of the paired line runs a guided six-wheel truck
in the same MuJoCo world as the ten cartons. See the
[runtime contract](../../docs/portable-factory.md#loading-a-truck-and-dispatching-its-manifest-124).
With the native engine and [browser prerequisites](../../docs/browser-runtime.md#build)
installed, run from the repository root. The Python fixture imports Playwright.

```sh
cargo build --locked -p forma-service --features mujoco
./scripts/build-browser.sh
npm ci --prefix bindings/browser
python scripts/html/verify_truck.py target/debug/forma-service target/truck
node scripts/html/verify_truck_wasm.mjs target/truck
```

The shared execution workflow saves inputs and raw reports in the
`physical-truck-dispatch` artifact. The Node script runs the same files
through the production browser binding.
It compares the full inventory, receipt times, fault decisions, phase
transitions and measured state. The fixture parameters are simulation
regression targets and have no hardware calibration.

| Trial | Cases | Docked | Packed | Expected outcome |
| --- | ---: | ---: | ---: | --- |
| Open lane and recoverable stops | 3 | 10 | 10 | One loaded truck clears the exit and stops |
| Jam, missed carton or cancellation on lane 2 or 9 | 6 | 9 | 0 | Hold before loading |
| Snag at the dock edge on lane 2 or 9 | 2 | 10 | 9 | Keep the tenth carton at the dock |
| Free-spinning tires or insufficient motor torque | 2 | 10 | 10 | Hold for insufficient travel |
| Low deck friction | 1 | 10 | 10 | Brake when cargo slips out of tolerance |

The distribution workflow checks the packaged service and a standalone
`Truck-Dispatch.html` in offline Chromium. It pauses during travel to
inspect all eleven locks, resumes to shipment, and checks a lane 9 snag
and clean reset. Run it with the installed bundle and manifest validator.

```sh
python scripts/html/verify_truck_browser.py "$BUNDLE" target/debug/examples/html_manifest "$CHROMIUM" dist/parity
```

## Steered delivery and physical unloading

Use the same native service and browser builds as for truck dispatch.
Run the two checks together so that the WASM host receives the exact
native fixture files and the same cancellation time.

```sh
python scripts/html/verify_delivery.py target/debug/forma-service target/delivery
node scripts/html/verify_truck_wasm.mjs target/delivery
python scripts/html/verify_delivery_browser.py "$BUNDLE" target/debug/examples/html_manifest "$CHROMIUM" dist/parity
```

The truck travels 5.4 m forward and changes lanes by 360 mm. It carries
the ten free cartons to fixed receiving beds. The native audit reconstructs
the ledger, checks individual contact pairs, and rejects altered inputs
and reports. See the [runtime contract](../../docs/portable-factory.md#steering-to-a-receiving-dock-and-unloading-124)
for geometry, control and acceptance limits.

| Intervention | Arrives | Unpacked | Remaining reservation |
| --- | --- | ---: | --- |
| Normal delivery | Yes | 10 | None |
| Steering torque limited to ±1 nN·m | No | 0 | Truck and all ten cartons |
| Obstruct receiver 2 or 9 | Yes | 9 | Truck and the obstructed carton |
| Cancel at 15.8 s during unloading | Yes | 0 | Truck and all ten cartons |

The shared execution workflow saves the `physical-truck-delivery` artifact.
The installed distribution check exports `Truck-Delivery.html`, opens it
offline at phone width, pauses during the turn, then verifies completion,
loss of steering and a blocked receiver. Its two views use the same live
MuJoCo frame. Playback speed changes the number of steps per update.

## Reverse parking and repeated loading

Use a single live execution for the entire [three-trip route](../../docs/portable-factory.md#repeated-truck-deliveries-124).
The native verifier writes pinned inputs and reports for the WASM check.

```sh
python scripts/html/verify_round_trips.py target/debug/forma-service target/truck-round-trips
node scripts/html/verify_truck_wasm.mjs target/truck-round-trips
python scripts/html/verify_round_trip_browser.py "$BUNDLE" target/debug/examples/html_manifest "$CHROMIUM" dist/parity
```

| Intervention | Received | Empty returns | Outstanding inventory |
| --- | ---: | ---: | --- |
| Three full batches | 30 | 3 | None |
| End stop blocks the feed rail | 10 | 1 | Truck and 20 waiting cartons |
| Cancel at 24 s while reversing | 10 | 0 | Truck and 20 waiting cartons |

The execution workflow retains the `physical-truck-round-trips` artifact.
The distribution workflow exports `Truck-Round-Trips.html` with normal
and blocked reloads. Its offline phone-width test pauses during reverse
parking and checks the original inventory and history through resumption.
The viewer follows the current batch and the count of all released cartons.
Reset and scenario selection deliberately start a new simulation.

## Physical handoffs and automatic replenishment

Run from the repository root with the installed MuJoCo service. The fixture
generator uses the Python standard library. The service owns every step,
reservation and inventory change.

```sh
python scripts/html/verify_pipeline.py "$BUNDLE/bin/forma-service" dist/parity/pipeline
```

Two indexing feeders push free cartons along X. A receiver on each row
then pushes the same carton along Y on a shared support deck. The two
logical buffer slots alternate. While one receiver moves, the next feeder
can stage a carton. Reusing a slot depends on the previous receiver's
measured completion. A fixed stop in the receiver path fills the buffer,
leaving later stock untouched. A timeout requires reconciliation.

The suite runs five and eight cartons to exhaustion and repeats the
five-carton trial with the second or third receiver blocked. Each folder
contains the generated MJCF, pinned configuration, machine package, task,
report and stderr. To replay a trial, pass its machine-package.json and
task.json to `forma-service execute`. Jam trials exit 1 with a JSON report.

### Contract

Set `factory.job` to the first transfer and declare the remaining bindings
in task action order. For example, a single two-stage handoff uses

```json
{
  "following": ["unload0"],
  "support": "deck",
  "minimum_support_n": 0.7
}
```

Place this object in `factory.pipeline` and omit `factory.parallel`.
Each action ID matches the corresponding job ID. Existing project
dependencies and exclusive resources determine concurrency. All jobs
must be zero-duration, feedback-gated transfers present at time zero.
Each carrier names its capacity-one resource and MuJoCo body. Each
entity names a free payload body in this example. A later transfer of
the same entity must depend directly on the earlier job and start at
its destination. An actuator may be reused under the same reservation
resource. The existing limit of 16 physical transfers applies.

For each admitted leg, Rust records the measured origin and requires
positive driver contact followed by zero driver force, support at or above
the declared threshold and the action's position, motion and dwell gates.
The travel condition uses displacement from the leg origin. Raw feedback
retains model-relative travel. Inspect `receipts[].leg` for local evidence
and `factory.ledger.history.events` for committed locations.

All stock exists at startup. The line replenishes from that stock in
one persistent world until depleted or blocked. This fixture has no
external restocking, recycling of finished bodies or automatic jam repair.

## External deliveries in one native world

The native MuJoCo service accepts repeated deliveries over standard input.
Use the pipeline suite above or generate and test a line directly.

```sh
python scripts/html/verify_stream.py "$BUNDLE/bin/forma-service" dist/parity/stream
line=dist/parity/stream/clear
"$BUNDLE/bin/forma-service" stream "$line/machine-package.json" "$line/task.json" <<'END'
{"sequence":1,"lot":"supplier-a","destination":"truck-1"}
{"sequence":2,"lot":"supplier-b","destination":"truck-2"}
END
```

Read one readiness line, then write one JSON object and read one result
per delivery. Keep stdin open to continue. EOF ends the session. A request
supplies the complete fixed manifest advertised in `slots`. Each slot must
be a free payload body used by the pipeline. The incoming manifest label
is `lot`. The positive sequence number identifies a delivery within this
process. Malformed, repeated or skipped requests return `rejected` without
consuming the next number or stepping physics.

The solver pauses while awaiting input. The existing 16-transfer limit
applies per batch. Each successful batch must finish all measured transfers,
retract the drives under rate limits and settle at neutral with supported
outfeed for 180 ms. Retraction times out after 30 simulated seconds.
A jam or failed return requires reconciliation and exits with status 1.
Queued deliveries cannot replace stranded loads.

Dispatch and receipt model an external logistics boundary. The last retired
poses remain frozen until the next request. At that boundary the host reuses
only the retired free-joint slots at the model's initial supply poses with
zero incoming velocities. The machine state and MuJoCo clock persist.
There is no simulated truck, mid-cycle refill or automatic crash recovery.

Save stdout as JSON Lines for the complete history. Each response contains
a lifecycle ledger with sequence-qualified identities, a slot-level execution
report, final boundary measurements and absolute solver start and end times.
Ticks and execution feedback are delivery-relative. Replay each ledger with
`audit-lifecycle`. Each digest covers the compact result before inserting
the digest field and links to the previous accepted segment. The process
retains the current cycle and chain head. Restarting opens a new session.

## Rolling deliveries and native crash recovery

Use `rolling` when each reusable free body has its own independent
pipeline, carrier bodies and actuators. Each task in the array binds one
opening entity and its route. All routes share a pinned package, support
geometry, configuration, solver and clock. Up to 16 routes are allowed.
Shared drives, shared clearance policies and multi-load routes remain
outside this mode. Existing `stream` commands retain whole-batch behavior.

Generate the two-route fixture and run the restart tests in a fresh directory.

```sh
service="$BUNDLE/bin/forma-service"
out=$(mktemp -d)
python scripts/html/verify_rolling.py "$service" "$out"
line="$out/clear"
"$service" rolling new "$line/machine-package.json" "$line/tasks.json" "$out/session" <<'END'
{"id":1,"op":"supply","slot":"carton0","lot":"A","destination":"truck"}
{"id":2,"op":"advance","steps":1100}
{"id":3,"op":"supply","slot":"carton1","lot":"B","destination":"truck"}
{"id":4,"op":"advance","steps":1450}
END
"$service" rolling resume "$line/machine-package.json" "$line/tasks.json" "$out/session" <<'END'
{"id":5,"op":"supply","slot":"carton0","lot":"C","destination":"truck"}
{"id":6,"op":"advance","steps":3000}
END
```

At command 5 the first slot accepts another delivery while the second
receiver is running. A refill checks for contact on a scratch copy before
replacing a retired free body at its pinned inlet. Neither the world clock
nor the other slot advances during exchange. After verified transfer, each
slot must return home and hold its outfeed pose under the stream rules.
A jam blocks the world for reconciliation, including after restart.

### Command and recovery semantics

- Read the initial ready line, then issue one JSON command per line. Use
  contiguous integer IDs starting at 1. The supply ID qualifies the entity
  identity. Rejected commands consume no ID. An advance runs 1–10000 shared
  steps, stopping early if idle or blocked.
- Use a fresh directory for new and the same directory for resume. One
  writer holds the journal lock. Commit files contain the command, slot
  state, receipts, previous digest and a hash of MuJoCo integration state.
  The service syncs before acknowledgement. On Unix it also syncs the
  directory. Store the journal on persistent local storage.
- A restart re-executes the committed commands from the pinned starting
  model, checks every record byte for byte and emits no historical shipments.
  Uncommitted steps roll back. Retry the last command verbatim after a lost
  response. A duplicate response contains the cached result. Consumers must
  deduplicate external effects by session and delivery ID.
- Recovery cost and disk use grow with the journal. Use the same build and
  solver environment for deterministic replay. A mismatch or missing
  acknowledged record stops recovery. This protocol covers the simulation
  and its inventory. It cannot roll back independently operated hardware.

## Shared paths in rolling mode

To coordinate a crossing, add a top-level `path_zones` array to **every**
task in the rolling tasks file. Name each exclusive physical area used by
that route, including the return stroke. For example, specify
`["intersection", "aisle"]` for both crossing routes and `["bypass"]`
for a separate inlet. Each list accepts 1–32 distinct names. Omitting
the field on all tasks keeps the independent-drive behavior above.

Rust reserves the entire set of zones, target axes and carrier bodies at
admission. No waiting delivery holds a partial reservation, so listing
resources in opposite orders cannot create circular waits. Reservations
last through supported outfeed and retraction. A jam keeps the owner and
blocks the world for reconciliation. This conservative policy can reduce
throughput when routes overlap only briefly.

Run the installed native checks and try closing the intersection.

```sh
service="$BUNDLE/bin/forma-service"
out=$(mktemp -d)
python scripts/html/verify_paths.py "$service" "$out"
line="$out/crossing"
"$service" rolling new "$line/machine-package.json" "$line/tasks.json" "$out/session" <<'END'
{"id":1,"op":"zone","zone":"intersection","closed":true}
{"id":2,"op":"route","slots":["carton0","carton2"],"lot":"A","destination":"truck"}
{"id":3,"op":"supply","slot":"carton1","lot":"B","destination":"truck"}
{"id":4,"op":"zone","zone":"intersection","closed":false}
{"id":5,"op":"advance","steps":4000}
END
```

- A route request lists eligible physical slots in preference order.
  Their stock components must match. The example sends A through carton2
  and queues B until the crossing opens. The selected route stays fixed
  once a payload enters the model. A single-slot supply still rejects
  direct attempts to refill an occupied slot.
- Inspect `state.paths` for owners, closures, waiting requests and their
  latest blocking reasons. A committed request may still be waiting outside
  the world. The queue is bounded by the slot count. Admission runs on
  requests, advances and releases in delivery order. Older waiters have
  priority on their first open choice. Unrelated work can proceed.
- Close only unowned zones. To withdraw delivery 3 while it waits, replace
  command 4 with `{"id":4,"op":"withdraw","delivery":3}`. This leaves
  active reservations alone. Resume uses the existing command journal.
- Coordinated native runs preview each step on a MuJoCo copy. The interlock
  stops before predicted positive contact between registered payloads or
  carriers outside a common active reservation. It adds solver cost and
  covers only these modeled participants over one step. Route declarations
  remain necessary. This is simulation logic, with no hardware safety claim.

### Portable surface finishes

Pass `--finish fixtures/surface-recipes/portable.json` to the ordinary
`--bundle` build to include an independent, editable CAD inspector below
a live workcell. Install the Studio dependencies first and use a bundle built
with the new `CadDocument.finish_glb` web binding. The inspector has its own
embedded copy of the CAD module and design. It does not change simulation
state, shade the live workcell or require a server. Paused and guided jobs
cannot include the inspector.

Omit the project for a finish-only page. In that mode a trusted local
`--finish-wasm` web package can replace the installed bundle. See the
[build and offline test](../../docs/surface-recipes.md#portable-finishes).

## Live checkpoint export with Rust

Use a trusted MuJoCo-enabled `forma-service`, the MuJoCo 4.1.0 shared library
and the matching `live-kit` directory. Start with a running interactive
position or transfer checkpoint with one active goal on the selected instance
and no queued program. The optional second checkpoint selects an alternative
initial condition for the same scene, world and machine.

```sh
forma-service live html clear.forma.zip live-kit yard.html blocked.forma.zip
forma-service live html arm.forma.zip live-kit rotary.html wide-arm.forma.zip
```

Export needs no repository, Python, Node, server or network. Supply a new
destination. Native replay checks the checkpoint before publication. The CLI
prints the manifest to stdout. The exporter embeds the validated, reserialized
checkpoint, so its digest describes the embedded bytes. Runtime hashes detect
corruption. They do not authenticate an untrusted HTML file or kit.

Open the HTML from disk in Chromium with WebGL2, workers, WebAssembly,
SubtleCrypto and DecompressionStream. The solver uses dynamic JavaScript
compilation. The content policy blocks external network connections.
Use Resume or Step to start, drag to orbit, and open Evidence to inspect
the source manifest, requests and inventory. Confirm transfer asks Rust to
reconcile measured contact. Save & pause downloads a live .forma.zip for
Reopen or native `forma-service live inspect`. Select the corresponding
trial before reopening. Reset reloads that trial's embedded state.
Native and Studio live HTML exports check the compiled model before download.
Groups 0–2 with nonzero resolved alpha support body-local boxes, spheres,
cylinders and indexed meshes with solid colors. Only interactive programs may
include a world plane with two positive display extents. Textures and other
visible shapes produce a geometry-specific error. Ordinary checkpoint saving
remains independent. Rebuild older live kits with `node bindings/studio/build-live.mjs`
after rebuilding the browser bindings to enable meshes. Delivery recordings
still require primitives. Use Run agent on an initial goal to record a replay.

### Inspect a run and its clock

Open **Inspect** or tap a body. The panel follows the displayed pose and
lists coordinates, events, assumptions and input lineage. Select another
body and press **Focus** to frame it. Drag to orbit, tap **Inspect** again
to collapse the panel, or use fullscreen. Inspection during replay reads
only recorded samples. It cannot submit commands or issue receipts.

Use `manifest.capabilities` (`forma.html-capabilities/1`) for decisions
across exporters. The mode map gives a version for `live`, `agent` and
`recorded_replay`. Zero means unavailable. Each enabled mode declares
its browser requirements and evidence source. The same block describes
checkpoint compatibility, seed applicability, network and model needs.
Older top-level mode names remain available to existing readers.

| Export | Live | Agent | Replay |
| --- | --- | --- | --- |
| Standalone task | Yes | No | No |
| Initial workcell goal | Yes | Local policy | Recorded in this session |
| Continued or forked workcell goal | Yes | No | No |
| Paired delivery forks | Yes | No | Embedded native measurements |
| Committed evidence | No | No | Embedded report |

For mixed alternatives, inspect `worlds[i].agent_eligible` before starting
an agent. A new policy starts from an unforked tick-zero goal. Resume or
step a restored checkpoint explicitly. During a policy run only the agent
may advance its worker. The worker rejects manual transitions, stock writes
and duplicate steps against an old tick. The stop action releases control
before inventory reconciliation. Reset starts a fresh trial.

Manual playback admits at most 100 ms of elapsed time per worker wakeup.
The clock shows overload and the cumulative wall time excluded from pacing.
Only actual solver ticks advance the simulation and its reservation clock.
The paired delivery viewer separately caps its live display interval at
120 ms. Both replay players seek by recorded source time across long frame
gaps, speed changes and pauses. Run `node scripts/portability/replay-clock.mjs`
to check two hours of timestamps, including a shared handoff boundary.

### Reproduce an installed release export

The workspace ships `runtime/live-kit` for individual workcells and ordered
visits, and `runtime/delivery-kit` for the [forked delivery experiment](../../docs/live-checkpoints.md#compare-two-delivery-forks-offline).
Both include the browser worker, viewer, Rust WASM, solver and notices.
The workspace manifest pins the executable and both kits. Use a trusted
distribution and keep its files together.

From an installed Linux bundle, with two matching in-flight saves, run

```sh
bin/forma-service live html clear.zip runtime/live-kit cell.html blocked.zip > cell.json
bin/forma-service live html --expect-manifest cell.json \
  clear.zip runtime/live-kit again.html blocked.zip
cmp cell.html again.html
```

The optional manifest check also covers every world in a `--sequence`.
A different machine, checkpoint, order or runtime invalidates the previous
manifest before publication. Re-run the reference trials after a change.
This checks consistency, not the identity of the publisher. Supply a fresh
output name. Do not redirect stdout into the previous manifest.

The [workspace release workflow](../../.github/workflows/release-wheel.yml)
installs the archive in a clean job, shuts down the dashboard and checks kit
hashes on both platforms before staging. Linux also runs offline Chromium
against the installed CLI. Reproduce that gate on Linux with Python 3.12,
Playwright and Chromium installed for the test driver, from a checkout of
the matching revision.

```sh
python scripts/installed-distribution-test.py \
  dist/forma-workspace-linux-x86_64.tar.gz --html-output dist/html
```

The `offline-html-linux-x86_64` artifact contains `report.json`, a timing
summary and the examples. Exporting existing saves requires no Python or
browser automation. Timing includes host work and varies between runs.
The native resume measurement includes process startup, restore and save.
The browser sequence includes worker startup and display work. Replay error is
reported in millimeters. The deterministic policy makes no inference calls.

For isolated solver timing, supply a new sidecar path to the installed CLI.

```sh
bin/forma-service live resume clear.zip 3000 plain.zip
bin/forma-service live resume clear.zip 3000 measured.zip --benchmark-out cost.json
cmp plain.zip measured.zip
```

`solver_s` sums native MuJoCo `mj_step` and `mj_forward` during the
requested continuation. It excludes startup, reconstruction, saving and
rendering. `wall_s` covers the continuation loop. `steps` counts the ticks
actually integrated up to the action boundary. `report_sha256` identifies
the output ZIP. Timing is never embedded in the save. The installed tests
compare both saves byte for byte and check the phase totals.

- `yard.html` pairs a single clear and obstructed transfer. `rotary.html`
  retains the two successful jaw and setpoint variants.
- `rotary-blocked.html` uses the same 72° command on the same hinge twice.
  Select the variant to move an 8 mm radius smooth stop from Y = 155 mm
  to Y = 81 mm. Contact must stop the arm short, the command must time out
  without a completion receipt and the second hinge must stay at zero.
  The worker and native CLI must agree on contact force, tick, positions,
  checkpoint state and inspection after a one-tick save and reopen.
- `delivery/FormaRust-Delivery.html` compares independent blocked and
  recovered forks with a recorded native reference. Generating fresh forks
  assigns new IDs. Reusing the exact input archives produces identical HTML.

### Prepare and qualify the kit

Use the Linux dependencies in the Shared native and WASM execution workflow,
including MUJOCO_DYNAMIC_LINK_DIR and LD_LIBRARY_PATH for the native library.
From the repository root run

```sh
cargo build --locked -p forma-service --features mujoco
bash scripts/build-studio.sh
node bindings/studio/build-live.mjs target/live-kit
python scripts/portability/verify_live_html.py target/live-kit target/live-html
```

The Python harness authors inputs and drives the tests. It exports each pair
twice from separate clean installation directories with the same pinned binaries
and kit. No timestamps or paths are excluded from byte comparison. The runtime
records the kit build commit. Startup measurements in report.json include page
load and trial selection and are outside the deterministic files.

The single-carton fixture exercises one handoff with a clear dock
and a rigid stop. The second scene uses two independent hinges and varies
the active jaw spacing and setpoint (72 or 30 degrees). Chromium runs offline
at desktop and phone viewport sizes. Each trial saves at tick one, reopens
and runs to completion or timeout, then returns to native for exact cursor
and inspection comparison. The historical DS–01 trace remains
a separate qualification.

### Continuous shipping yard

Run the [installed workcell](../../docs/workcell-projects.md) with a single
MuJoCo world for the entire unload, reload and departure.

```sh
"$BUNDLE/bin/forma-service" live project "$BUNDLE/fixtures/projects126/shipping-yard" \
    target/project-shipping-yard --html "$BUNDLE/runtime/live-kit"
```

Open `target/project-shipping-yard/world.html` offline and choose **Resume**.
All eight 400 kg pallets start in the model. Overhead pushers move the four
inbound pallets onto the receiving dock and four distinct outbound pallets
onto the flatbed. The truck travels 7 m on a straight slide. Friction on
the deck carries the outbound loads. The model constrains pallet rotation
and uses simplified box contacts. It omits road steering and suspension.
Each handoff requires driver contact, release, destination support and a
settled load. Dispatch also requires successful departure with the loads.

### Sequence export, agent and replay

The separate `--sequence` regression uses two independent copies of the
single-carton workcell. Each copy has its own lot, transfer, reservation
and journal. The viewer stages each checkpoint in order and sums confirmed
dispatches. Run the preparation commands above followed by

```sh
python scripts/portability/verify_sequence.py target/live-kit target/forma-studio.html target/live-html/sequence
```

The test compares `sequence.html` from two isolated installs and writes
`sequence.json` with timing and evidence. Changing the second drive gain
from 1000 to 800 must change its model digest and HTML, and the exporter
must reject the earlier manifest. To export your own sequence, supply the
first transfer, its blocked variant and a distinct tail transfer.

```sh
forma-service live html first.zip live-kit sequence.html blocked.zip --sequence second.zip
```

Each nominal checkpoint must have its own lot and transfer ID, the same
selected instance and scene, and an initial accepted goal.

1. Open `sequence.html` offline and choose **Run agent** for the sequence.
   **Resume** runs the selected checkpoint manually. **Reset** discards the
   current recording. **Variant** selects the obstruction on the first transfer.
2. The local policy attaches to the selected instance, observes its revision
   and issues the pinned position goal. No model is required. Each ten-tick
   batch uses the frozen worker, with its interval timer off. A loaded slide
   with under 0.02 mm progress per batch and over 5 mm remaining for half a
   simulated second triggers a stop. Rust separately checks measured contact,
   settled support and destination before dispatch. Operator cancellation
   ends the session without requesting credit. Recordings stop at 20,000 samples.
3. After the run, use **Replay** to seek, select handoffs and change playback
   speed. Replay uses sampled worker poses and the source simulation clock.
   Evidence separates recorded contacts and the terminal inventory decision.
   Playback is local to this tab and sends no commands. The test compares
   the drive and carton at tick 500 and the end of every handoff with native
   controls within 2 mm and checks the full journal and receipt outcomes.
4. In standalone Studio, open **Machine agent**, reopen a supported live ZIP
   and select **Export live HTML**. This pauses the worker and exports that
   one in-flight checkpoint with the shared Rust packager. At nonzero ticks
   the file opens for manual continuation. Start a fresh local policy only
   at tick zero. Session credentials and previous control authority are excluded.

## Recorded evidence comparisons (#124)

The installed Rust command `forma-service live html --replay RECORD.json SHA256 OUTPUT.html`
packages an already committed comparison with live operations disabled.
See [installed evidence](../../docs/installed-evidence.md) for the headless
transfer, locator and moisture runs and their offline acceptance matrix.
