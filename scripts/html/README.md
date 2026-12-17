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

## Ten-carton verification (#124)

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
report, stderr and a per-carton table. The audit mutates a copy of the
open report to test rejection of missing, duplicate, stale, unsupported,
still-loaded or misattributed evidence. These checks never write inventory.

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
