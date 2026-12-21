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
