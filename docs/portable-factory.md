# Virtual factory runs

This experimental v1 target runs finite, declarative jobs in Rust. The mill
and warehouse fixtures are independent examples. They reuse the lifecycle
ledger from #119. No deployed OpenIndustries or OpenForma inventory is changed.

## Run offline

Use a trusted bundle built from this branch and its matching Python wheel.
The compiler needs the bundle locally. The resulting HTML contains only the
factory inputs, viewer and Rust WASM binding. No MuJoCo or network is required
to open it. The existing live machine compiler remains in scripts/html.

```bash
python -m pip install --no-index --no-deps "$BUNDLE"/wheels/forma_rust_client-*.whl
forma-factory --bundle "$BUNDLE" --output factory.html fixtures/factory/*.json
```

Python callers can import `compile_factory` from `forma_client.factory` and
pass a bundle Path and a sequence of project Paths. The API returns HTML.
The native service preflights each project with no operator interventions.
A normal run must finish. A missing or corrupt runtime, unknown input field
or invalid project fails the build. Treat bundles as executable code.

Try holding Packing before starting the mill. The loom and recycling continue.
When the remaining jobs are waiting, save the run, reopen the file, restore
the JSON and resume Packing. A hold prevents new starts. Active jobs finish.
Next jumps to an arrival or completion. Run advances one simulation tick per
step. Changing playback speed changes only the delay between steps.

## Execution contract

The native command `forma-service factory` reads a JSON object on stdin.
The generated WASM binding exports `factory(json)` with the same response.
Both return a snapshot or a structured error. For a headless fixture run:

```bash
jq '{project: ., until: 26, inputs: []}' fixtures/factory/mill.json | "$BUNDLE/bin/forma-service" factory
```

A project names its version, initial ledger stock, resource capacities and jobs.
Each job declares an ID, resource, positive duration, station, lifecycle action,
optional arrival tick, dependencies and signed priority. Higher priorities
start first, with ID as the tie-breaker. Simultaneous completions commit in
ID order before operator commands and new starts. Every action must pass a
ledger preview before it can reserve its entity IDs and one capacity slot.
Quantities use exact pieces, milligrams or millimeters. To split a lot, supply
a balanced transform with a new ID for every output, including the remainder.
Transfer evidence must start with `virtual/`. No physical measurement is inferred.

The optional input log uses unique command IDs, nondecreasing ticks and
zero-based expected command revisions. For example:

```json
[
  {"id":"pause","tick":1,"expected_revision":0,"change":{"op":"hold","resource":"Packing"}},
  {"id":"go","tick":30,"expected_revision":1,"change":{"op":"resume","resource":"Packing"}}
]
```

A cancel change takes a job ID in the `job` field and releases reservations
without committing an effect. A dependent job waits for actual completion.
Retries with identical content are ignored. Changed retries, stale revisions
and time reversal return errors. Each snapshot is reconstructed from the
project and log up to the inclusive requested tick. Save files bind commands
to the project digest. This provides deterministic replay for small projects,
with no shared database or transactional guarantees between independent hosts.
The initial bounds are 256 jobs, 512 input entries and 1024 opening lots.

## Verification and limits

Run `cargo test -p forma-core --test factory`. After installing the client wheel
and Python Playwright, run `python scripts/html/verify_factory.py "$BUNDLE" "$CHROMIUM"`.
The suite compares native, DOM-free Node and offline Chromium results including
rejections. The current examples exercise virtual operations only. Hardware
feedback, production persistence, shifts, continuous replenishment, partial
reservations, general scene export and live robot recovery remain separate work.

## Connecting one transfer to live MuJoCo

The live machine compiler accepts a factory binding in the task. See
`fixtures/feedback-transfer/task.json`. The bound job starts at tick zero,
reserves the machine and carton, and uses zero duration with evidence
`mujoco`. Only the machine execution path can complete it. The virtual
factory entry point rejects this binding. One tick represents one millisecond.

Measured events use the first millisecond tick at or after the observation.
The conversion tolerates up to `1e-7` ms of solver noise above an integer.
A manifest can open at tick zero. Transfer completions and stream dispatches
start at tick one. Each streamed lot uses its own elapsed time through the
return home, while the solver clock continues across lots. Independent virtual
jobs advance only through fully elapsed milliseconds during a live run.

The final action checks the actuator and the free carton's travel, position
on all three axes, linear speed and angular speed through a settling interval.
Try the missed-carton case. The pusher reaches its target while the carton
stays put. A fault or cancellation retains the reservation for reconciliation.
The ledger records the last confirmed station. Check the measured pose before
attempting recovery.

Independent virtual jobs can progress during the transfer. At termination the
scheduler advances remaining runnable virtual jobs to completion. Dispatch
updates the ledger only. The carton stays in the model. This example has no
automatic recovery, hardware control or second physical machine.

With the live HTML bundle, manifest helper, Playwright and Chromium available,
generate the offline cases and compare them with native execution.

```bash
cargo test -p forma-core --test factory_feedback
python scripts/html/verify_transfer.py "$BUNDLE" target/debug/examples/html_manifest "$CHROMIUM" dist/parity
```

## Bounded recovery in simulation

A machine configuration may declare up to 16 authorized clearance options.
Each names an obstruction body, a separate machine axis and an absolute
setpoint in the axis units. The model author must establish which setpoints
are safe and sufficient for the load. The configuration hash covers the list.

```json
"transfer_clearances": [
  {"obstacle":"barrier","axis":"lift","target":75},
  {"obstacle":"barrier","axis":"lift","target":50}
]
```

At the final transfer timeout, Rust checks for an unfinished axis movement
after the commanded trajectory ended and positive measured contact between
the payload and a listed obstacle. It chooses the shortest eligible command
that leaves time for dwell, breaking ties by declaration order. The original
drive stays commanded. The auxiliary axis moves under its rate limit in the
same simulation. A successful receipt requires the auxiliary target and every
original completion condition. No new attempt is allowed after a second
timeout. Faults in the physics engine never trigger a retry.

Inspect the report's `recovery.feedback` for the observed pose at timeout.
The inventory station remains the last confirmed one until verification.
An unsuccessful transfer stays reserved for review. The clearance options
are specific to simulated machines that can tolerate continued drive force.
This policy does not infer collision-free paths or authorize hardware use.

The verifier adds three ten-carton scenarios. The third carton is simulated
in MuJoCo. Nine independent virtual shipments share a bypass resource.
The movable barrier permits all ten orders to finish. A jammed barrier or
missed load leaves one carton reserved while the other nine ship.

## Concurrent physical transfers

One machine package can describe a composite workcell. Put every machine,
payload and actuator in one MJCF model. In the task, keep the first transfer
ID in `factory.job` and place additional transfer IDs in `factory.parallel`.
For example, `"job":"move1","parallel":["move2","move3"]` binds the three
task actions to those jobs in order. The task machine ID identifies the cell.
Each job names its own resource as its carrier. Every clearance option must
name its owning job in `job`.

Rust requires distinct carriers, payloads and controlled axes, including
clearance axes. Each action must verify its own payload. A parallel group
supports 2–16 position-controlled transfers ready at tick zero. All must
acquire their reservations before the first step. Single-transfer tasks
retain their original sequential semantics.

Each tick combines actuator commands, steps the world once, validates the
sample and evaluates active controllers against that same sample. A finished
controller keeps its last commanded setpoints. A local timeout can trigger
one clearance attempt. Unconfirmed loads stay reserved. Other controllers
can finish and release their own dependent jobs. A global engine or physical
limit error stops the entire group. The final group status is faulted if
any transfer remains unconfirmed. Inspect `machines` by job ID and
`factory.gates` for per-job receipt times in milliseconds or null.

Run the installed bundle test with the same prerequisites as above.

```bash
python scripts/html/verify_workcell.py "$BUNDLE" target/debug/examples/html_manifest "$CHROMIUM" dist/parity
```

The offline examples use separate shuttle lanes. Every carton moves in
MuJoCo. Dispatch is a virtual ledger operation that leaves the body in the
model. These examples do not implement physical handoffs, repeated feeding
or collision avoidance between machines sharing a travel path.

## Loading a truck and dispatching its manifest (#124)

The optional `truck_dispatch` object in the pinned MuJoCo configuration
continues those parallel transfers on the same 2 ms clock. The project
opens with one truck at the dock and one free carton per transfer. It
contains only these transfers. A timed shipping job, extra stock or a
second job claiming a slide or wheel fails validation. The existing
examples without this object keep their virtual dispatch behavior.

See [the executable fixture](../scripts/html/verify_truck.py) for all
fields and [the verification commands](../scripts/html/README.md#physical-truck-dispatch).
The contract names the truck body, deck, road, matched wheel and tire
arrays, destination and a slot for each dock job. Slots name the slide,
pusher and barrier geometry and specify a longitudinal offset from the
truck center. The model uses 30 mm cubes and an 8 mm pusher overhang.
The chassis slides along Y and settles vertically. Only the wheels drive
it. Each wheel axis declares `control: "velocity"` and `unit: "rad/s"`.
Its entry in `feedback.positions` is measured angular velocity. Existing
position axes keep their original units and feedback.

1. Rust waits for every dock receipt, checks that the cartons are still
   supported on their beds and confirms the truck is parked on the road.
2. The pushers extend across the gap and retract. Each load requires
   measured pusher contact on the outward stroke followed by 180 ms of
   release with the pusher home. During that dwell the carton must be
   stationary in its slot, supported by at least 0.70 N on the deck with
   zero bed, pusher and barrier contact. Each accepted load records one
   `pack` event. A missed stroke can leave a partially loaded vehicle.
3. Only a full manifest enables the wheel drives. Rust checks deck
   support, road contact and cargo position on every driving step. Loss
   of retention or lack of progress commands braking and holds shipment.
   The rear must clear the exit, the truck must travel to within 50 mm
   of the requested distance, and the vehicle and cargo must settle for
   180 ms before Rust records `haul` and a single `dispatch` of the truck
   with its contents.

`receipts` and `factory.gates` describe the original dock transfers.
`truck_dispatch.loads` contains the subsequent contact evidence.
`factory.load_gates` and `factory.dispatch_tick` give the corresponding
inventory times in milliseconds. A fault or cancellation leaves the
last committed placements and reservations under
`reconciliation_required`. Consult live coordinates for the actual
positions of stranded bodies. The model covers one outbound trip on a
straight guide, without steering, unloading or vehicle reuse.

## Steering to a receiving dock and unloading (#124)

Set `truck_dispatch.delivery` to keep stock in the simulated factory.
The original shipment mode retires a truck and its contents at the exit.
In delivery mode, passing the exit is an intermediate measurement. The
same vehicle and cartons remain active throughout the trip.

The [delivery fixture](../scripts/html/delivery_fixture.py) specifies the
target deck center in world millimeters, rear axle offset, wheelbase,
straight and turning distances, steering axes, unloading stroke and a
fixed receiving bed for each dock job. Two front hubs have a steering
hinge followed by a rolling hinge. The six roll drives generate traction.
The truck can translate along all three axes and yaw. Roll and pitch
remain constrained. Neither the chassis nor the free cartons have a
position drive.

Rust uses the measured rear axle position, heading and lateral error to
steer through a lane change. The reference curve changes steering angles
only. Measured cargo positions are transformed into deck coordinates
before checking retention. Insufficient steering response or more than
45 mm of lateral tracking error commands braking. Before unloading,
both steering joints must have deflected by at least 8° and the chassis
must have yawed by at least 5°. Rust then requires a continuous 180 ms
stop with less than 5 mm/s speed, lateral error at most 4 mm, longitudinal
error at most 10 mm, final heading within 0.25° and steering within 1°.

Arrival moves the truck with its contents to the receiving station in
one `haul` event. Ten truck-mounted pushers extend independently toward
the receiving beds and retract. Each `unload/<job>` event requires
measured pushing force followed by at least 180 ms with the pusher home,
the carton settled on its assigned bed, at least 0.70 N of bed support
and zero deck and pusher force. A blocked carton stays packed and
reserved. Released cartons are immediately available at the new station.
The final successful inventory contains the empty truck and ten loose
cartons at the destination. There is no external shipment.

Inspect `truck_dispatch.arrival`, `truck_dispatch.unloads` and the
steering, heading and tracking peaks alongside `factory.arrival_tick`,
`factory.unload_gates` and the lifecycle history. In this mode
`factory.dispatch_tick` remains null. The route is one forward lane
change between parallel docks. It does not cover reverse parking,
obstacle avoidance, suspension dynamics or hardware operation.

## Repeated truck deliveries (#124)

Add `truck_dispatch.round_trips` alongside `delivery` to run a finite
shuttle service. The [example](../scripts/html/round_trip_fixture.py)
starts with one truck and thirty individually identified, free cartons
in one MuJoCo instance. The original ten transfer jobs own the first batch.
Each of the one or two additional batches maps those same lanes to new
carton bodies and geometries in opening stock. Each batch also identifies
its feeder fingers and signed comb stroke. Missing stock, reused IDs,
incompatible drives and insufficient receiving space fail at binding.

After each set of ten measured releases the truck backs along the same
S-curve. Rust reverses heading correction and commands negative wheel
velocities. The last 1.2 m is the approach to the loading dock. The return
requires a clear deck, road contact, measured steering and yaw, simultaneous
reverse rotation of all six wheels and a continuous 180 ms stop. The
fixture checks the original pose to within 1.5 mm laterally, 1 mm along
the lane and 0.1° in heading. Each wheel must slow below 0.05 rad/s and
the chassis below 1 mm/s.

Only a confirmed return releases the next batch for staging. The empty
dock pushers withdraw, a motorized comb moves the queued cartons sideways
onto the lanes and the comb retracts. The same slides advance the cartons
to the dock. Each transfer needs measured finger and pusher contact, then
a stable release on its own bed before loading. The truck fills receiving
slots from far to near at 45 mm spacing. Earlier loads must stay supported
in their slots during later trips. The truck also returns after the last
delivery. It waits empty when the declared supply runs out.

`truck_dispatch.trips` records the per-trip carton IDs, staging forces,
loads, arrivals, unloads and parking measurements. `factory.trips` holds
the corresponding inventory clocks. First-trip operation names stay
unchanged, followed by `return`, then `trip/2/...` and `trip/3/...`.
Each round adds 32 ledger events, including two transfers of the truck.
An interruption preserves the last confirmed placement and reserves the
truck and outstanding stock for reconciliation. The live pose can differ
from that placement during a drive. No cartons leave the simulated world.

This is a bounded supply and storage model on level ground. The reverse
route retraces the outbound lane. The simulation has no external restocking,
traffic negotiation or automatic clearing of a jammed feed rail.

## Two-machine contention (#114)

This experiment uses a standalone virtual account with one Rust writer per
journal. It runs independently of the finite scheduler and live physics.
It does not update a live workcell, a .forma.zip archive or external stock.

From the repository root with the [browser build prerequisites](browser-runtime.md#build)
and Node 22, run on Linux:

```bash
cargo build --locked -p forma-service
cp target/debug/forma-service target/forma-default
bash scripts/build-studio.sh target/agent-studio.html
npm ci --ignore-scripts --prefix scripts/portability
(cd scripts/portability && npx playwright install --only-shell chromium)
node --experimental-vm-modules scripts/portability/contention.mjs > target/inventory-contention.json
```

The [opening manifest](../fixtures/factory/inventory/contention.json) gives two machines
a shared clamp, one 1,000 mg steel blank and three active lot slots. The CLI
uses a fresh process per request. Studio reloads the local HTML with networking
disabled and reads IndexedDB. The headless consumer reopens the journal in a
fresh WASM instance with no DOM or host imports. The test compares every
response and subsequent inspection with the uninterrupted Node consumer.

Both machines request revision zero. Only one may win. The independent race
records whichever request reaches the writer first. The ordered replay fixes
east first so that transaction order is identical across hosts. A 600 mg cut
returns 400 mg to stock. West reserves and cancels that remainder. Two partial
holds then follow the stock through a second split, ending at 600 + 250 + 150 mg.
A separate Studio check aborts the write of the first cut before acknowledgement.

### Journal contract

Pass one JSON request per invocation. For example, with Python available only
to wrap the fixture as JSON:

```bash
slot=$(mktemp -d)
python -c 'import json,sys; print(json.dumps({"open":json.load(sys.stdin)}))' < fixtures/factory/inventory/contention.json | target/forma-default inventory "$slot"
echo '{"apply":{"operation":"hold","owner":"east","expected_revision":0,"tick":17,"action":{"kind":"reserve","lot":"blank","amount":{"material":"steel","unit":"mg","quantity":1000},"tool":"clamp"}}}' | target/forma-default inventory "$slot"
echo '"inspect"' | target/forma-default inventory "$slot"
```

- Use `preview` in place of `apply` for a read-only projection. Inspect and preview
  never publish. Each successful new apply advances the account revision once.
  Ticks are explicit and nondecreasing. Retry with the exact original command
  after an uncertain acknowledgement. Changed payloads conflict.
- A reservation's operation ID is its durable key. Only its owner can
  `release` it (cancellation) or `commit` it with `reservation`, `used`,
  `product` and a fresh `remainder` ID if stock remains. Unused claims and
  tooling are released. Other claims move to the remainder. Material outputs
  retain their ancestry in the lifecycle ledger.
- Each lot has one material and one exact positive unsigned 64-bit quantity
  in mg, mm or pieces. No implicit conversions or rounding are allowed.
  Keep original JSON text for integers beyond JavaScript's safe range.
  Capacity counts active lots. The 1,024-command limit reserves space to
  release every outstanding claim. The trusted journal replays on every call.
- Native serializes writers on a directory lock and atomically replaces the
  journal. Offline Studio exposes `await formaInventory(slot, requestText)`
  and acknowledges after the IndexedDB transaction completes. For a headless
  consumer, `inventory(savedText, requestText)` in the scene WASM entry returns
  JSON text. Supply an empty string only for absent storage. Serialize reads
  and writes, publishing the returned checkpoint if present before acknowledging.
  The Node experiment uses one synchronous writer with atomic rename.

### Reading active claims

Read `claims` alongside the existing reservation fields. Each entry identifies the
current `lot`, its `owner` and the `kind` of claim. An empty map means no active
claims. The map describes current custody and grants no authority to a caller.

| Kind | Key | Owner and lifetime |
| --- | --- | --- |
| `exclusive_input` | Entity ID | The selected workcell owns the whole input while reserved. A blocked assembly keeps its entire kit. The mill retains active work and unopened inputs, excluding free offcuts and nested parts. An assay retains only unaccepted samples. |
| `exclusive_tool` | Tool lot ID | The selected production workcell reserves the tool for its current operation. The tool survives consumption of the inputs. |
| `transferable_hold` | Reservation operation ID | The journal records the reserving machine, exact `amount` and optional `tool`. When another hold consumes part of the lot, the remaining claim follows the remainder with its original owner and quantity. |

For production, only the pending ticket claims inputs and tools. Its `machine`
names the station within the workcell. Future tickets do not claim stock.
For shared inventory, a different machine must acquire its own hold before it
can act. A split never grants another machine permission to release or spend a hold.

The map lives on the inventory journal, including routing's `routing.stock`,
or on `process.ledger`, `assembly`, `assay` or `production` for pinned sequences.
Replay derives claims from the pinned inputs and verified history. Older saves
without the map retain their original reservation checks. When a map is present,
it must match replay in full.

## Warehouse transactions (#114)

Use the same virtual journal and host adapters as the two-machine experiment.
After the build and install steps above, run both checks from the checkout.

```bash
node --experimental-vm-modules scripts/portability/warehouse.mjs > target/warehouse-transactions.json
node --experimental-vm-modules scripts/portability/contention.mjs > target/inventory-contention.json
```

The warehouse experiment uses the three deliveries and order destinations
from [the warehouse project](../fixtures/factory/warehouse.json). The journal
opens with the following manifest.

```json
{
  "schema_id": "forma.inventory/1",
  "account": "bay",
  "capacity": 2,
  "initial": [],
  "machines": ["inbound", "forklift", "picker", "outbound"],
  "tools": [],
  "warehouse": {"dock": "dock", "receiving_slots": 1, "dispatch_per_tick": 1}
}
```

The optional warehouse object enables three additional actions. Each uses
the existing operation ID, owner, expected revision and explicit tick.
Machine IDs identify participants. The manifest does not grant role-specific
permissions.

- `receive` accepts a unique delivery ID and a fresh single-component entity.
  A lot occupies one dock slot until moved. Staged lots appear in `lots` and
  `warehouse.locations` and cannot be reserved.
- `store` moves a dock lot by ID into the account if a storage slot is free.
  Capacity counts lots, independent of their quantities. A full bay leaves
  the lot on the dock. A manufacturing split consumes a free bay slot.
- `dispatch` requires a unique shipment ID, a destination and a reservation
  covering the whole stored lot. Only its owner can ship it. For a partial
  shipment, split the lot first and reserve the resulting shipment lot.
  Dispatch retires the lot and frees its storage slot and tool atomically.
  The rate counts successful shipments per explicit tick. Replaying receipts,
  previewing or reopening cannot reset that count.

The shared execution workflow uploads the ordered control trace and race
winners as `warehouse-transactions`. Native processes and offline Studio tabs
compete for one dock slot. Headless Node serializes requests through one
writer. Arrival order may vary. For fixed inputs all three hosts must match the
uninterrupted control after every request. The test checks each lot's location
and destination and accounts for all 24 pieces through ticks 10, 11 and 12.
It also aborts a Studio dispatch write before acknowledgement and reopens
the journal to verify recovery. These are virtual transfers only.

## Shifts and bounded catch-up (#115)

Use `forma-service schedule DIRECTORY` with JSON on stdin. Each directory
has one virtual schedule in `schedule.json`. Offline Studio exposes
`await formaSchedule(slot, requestText)` in a separate IndexedDB database.
The private scene WASM export `schedule(savedText, requestText)` returns
JSON text. Start with empty saved text. Like inventory, serialize writes
and atomically publish any returned checkpoint before acknowledging it.
Keep the original checkpoint string to preserve integer precision.

```bash
slot=$(mktemp -d)
python -c 'import json,sys; print(json.dumps({"open":{"project":json.load(sys.stdin),"shifts":{"Loom":[[0,6],[10,80]]}}}))' < fixtures/factory/mill.json | target/forma-default schedule "$slot"
echo '{"advance":{"id":"first","expected_revision":0,"target":80,"max_ticks":7}}' | target/forma-default schedule "$slot"
echo '"inspect"' | target/forma-default schedule "$slot"
echo '{"advance":{"id":"next","expected_revision":1,"target":80,"max_ticks":73}}' | target/forma-default schedule "$slot"
```

- Opening runs the existing virtual factory through tick zero. Each calendar
  contains ordered, non-overlapping half-open working windows `[start,end)`
  in integer project ticks. Omitted resources are always open. A job may
  finish exactly at close. It starts only if the remaining windows can
  cover its duration. Gaps pause work without releasing stock or capacity.
  `paused` lists these running jobs. Unrelated resources keep working.
- At each boundary, due jobs commit by ID, controls apply in input order,
  then ready jobs compete by descending priority and ascending ID. Arrivals
  are inclusive. All dependencies must have completed. Hold blocks new
  starts. Cancellation frees locks without producing material or satisfying
  dependencies. An already completed job cannot be cancelled.
- Advance through `min(target, tick + max_ticks)`. Each request covers 1 to
  4,096 ticks. The receipt reports the actual tick and remaining distance.
  Continue with a new ID and the next batch revision. Time must advance
  beyond the committed tick. Supply optional `inputs` in this batch's
  interval, excluding the previous tick and including the reached tick.
  Controls use the separate `input_revision` sequence from the factory
  contract. No host clock, render frames or sleeping threads drive the run.
- Inspect and exact batch retries publish nothing. A retry returns the
  original receipt with current state. Changed duplicates, stale revisions,
  rollback and invalid controls leave the journal unchanged. A trusted
  checkpoint contains the opening and accepted advances. Replay reconstructs
  the ledger and schedule from that history. Limits are 256 jobs, 512 shift
  windows, 512 control entries and 1,024 batches. The tick budget bounds
  virtual progress per call. It does not cap the CPU cost of replaying history.
- This journal owns a separate virtual run. It cannot inject sensor evidence
  or finish measured jobs. Existing live workcells retain their feedback
  and fault reconciliation contracts.

After the same setup as the inventory experiment, run both workloads.

```bash
node --experimental-vm-modules scripts/portability/schedule.mjs mill > target/shift-mill.json
node --experimental-vm-modules scripts/portability/schedule.mjs warehouse > target/shift-warehouse.json
```

The mill shares a loom between cutting and folding. The warehouse limits
receiving, forklift and dispatch capacity. Both cancel a paused rush job,
restart at several boundaries and compare the final job history against
one uninterrupted advance. A second policy changes IDs, priority, capacity,
arrival time, shift windows and declaration order. The independent writer
race allows either winner. The [portability matrix](portability.md#candidate-inventory-matrix-114)
requires the complete ordered traces on Linux and Windows.
