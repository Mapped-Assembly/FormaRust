# Run a workcell with or without a viewer

The [catalog](demo-catalog.md) distinguishes physical actions from recorded, virtual and scripted steps. Four projects share the installed Rust command. The single-carton yard and rotary cell demonstrate individual moves. The ten-carton line and shipping yard run complete batches. Only the five project files change.

## Run from the extracted workspace

From the directory containing `forma-demo`, use a new output directory for each invocation. No running service, browser, model, Python interpreter or legacy application is needed for the native run.

```sh
BUNDLE="$PWD/forma-demo"
"$BUNDLE/bin/forma-service" live project "$BUNDLE/fixtures/projects126/yard" yard-result
"$BUNDLE/bin/forma-service" live project "$BUNDLE/fixtures/projects126/rotary" rotary-result --html "$BUNDLE/runtime/live-kit"
"$BUNDLE/bin/forma-service" live project "$BUNDLE/fixtures/projects126/transfer-line" line-result --html "$BUNDLE/runtime/live-kit"
"$BUNDLE/bin/forma-service" live project "$BUNDLE/fixtures/projects126/shipping-yard" visit-result --html "$BUNDLE/runtime/live-kit"
```

The first command runs headlessly. The second runs headlessly and also writes `rotary-result/world.html`. Add the same `--html` option to the yard command to inspect a transfer. Open the HTML offline and choose **Resume**. Only the single-carton yard uses **Confirm transfer**. Batch projects advance and reconcile automatically. Open **Evidence** to inspect the journal and measured contacts. Save the result and compare it with `final.forma.zip`. Where available, **Run agent** selects a different control policy and may stop early. Replay cannot advance a checkpoint.

A valid physical failure exits normally. Read `accepted` in `result.json` before counting success. A rejected input exits with an error before publishing results.

| Output | Meaning |
| --- | --- |
| `start.forma.zip` | Tick zero, selected instance, accepted goal, pinned model and initial reservations. The browser receives these bytes. |
| `final.forma.zip` | Native solver state, action history and inventory after the decision. A compatible host can inspect the archive using `forma-service live inspect`. |
| `result.json` | Project and checkpoint hashes, target, measurements, terminal tick, motion status, acceptance and any inventory rejection. |
| `world.html` | Optional #118 offline export of the start checkpoint. Each live run makes its own measurements. |

## Project contract

Place `project.json` beside a standard [live workcell](live-checkpoints.md). The [yard](../fixtures/projects126/yard/project.json) and [rotary](../fixtures/projects126/rotary/project.json) directories contain the complete inputs. The following declaration targets the shipped yard.

```json
{
  "schema_id": "forma.workcell-project/1",
  "configuration_sha256": "dbf2508cfc161de2ab8f7e49a1b2760f63d613644a0b32e654fddce420fd7284",
  "instance": "west",
  "position": 150,
  "unit": "mm",
  "requires": [
    "physics.interactive",
    "inventory"
  ],
  "acceptance": "confirmed_transfer"
}
```

| Existing contract | How the project uses it |
| --- | --- |
| [Scene and machine selection](../crates/forma-core/src/execution/instance.rs) | `observation.json` sets the world, run, scene revision, instance, pose, axes, frame and scope. `instance` must match the selection. A project cannot authorize a different copy. |
| [Machine and solver bindings](../crates/forma-core/src/physics.rs) | `configuration.json` pins the MJCF and maps axes to real actuators. Its SHA-256 must agree with the project, observation and machine package. Preserve the canonical compact JSON when changing pins. |
| [Process and action](../crates/forma-core/src/execution.rs) | One absolute position uses the authorized action in `machine-package.json`. A scalar must be in range and in the declared `mm` or `degree` unit. Completion requires simulated feedback, a positive position tolerance and dwell, plus a bounded timeout. |
| [Host discovery #112](../crates/forma-core/src/capabilities.rs) | `requires` must contain exactly `physics.interactive`, plus `inventory` for a transfer and `factory` for a shift calendar. The compiler negotiates each requirement. The offline host restores the compiled goal through the pinned WASM and MuJoCo adapters. |
| [Scheduling #115](../crates/forma-core/src/factory/schedule.rs) | Optional `shifts` maps the selected instance to sorted, nonoverlapping half-open windows in solver ticks. Omission means continuous availability. Starting at tick zero, the operation must fit through its timeout plus one boundary tick without an off-shift gap. Adjacent shifts can share a boundary. This check grants no production credit. |
| [Inventory #114](../crates/forma-core/src/execution/transfer.rs) | A configured transfer requires `confirmed_transfer`. The Rust ledger reserves its lot and checks revision, owner, tick and operation on reconciliation. A confirmed return to source earns zero dispatches. A jam retains the reservation. |
| [Portable evidence #118](../crates/forma-core/src/execution/live.rs) | The authoritative clock counts integrated steps, excluding command revisions. The same live cursor carries measured state, receipts and reservations across hosts. |

`settled_motion` qualifies only a position move without a transfer. For `confirmed_transfer`, completing the drive is insufficient. The solver must observe driver contact, release, sufficient support and a stable destination for at least ten samples. Native reconciliation and the browser’s **Confirm transfer** control use the same `html-confirm` operation ID for idempotent inventory comparison.

## Continuous transfers

The [line](../fixtures/projects126/transfer-line) and [shipping yard](../fixtures/projects126/shipping-yard) use `confirmed_batch` and checkpoint profile `interactive-batch/1`. Each starts one MuJoCo 4.1.0 world. The controller changes force-limited servo targets. It never resets the world between moves, writes a payload pose or creates a replacement load.

| Project | What counts | Where the claim ends |
| --- | --- | --- |
| Transfer line | Ten independently moving free cartons in parallel. Each starts at X = 28 mm. Its pusher must make contact, reach 100 mm and release the carton at X = 123 ± 3 mm. Each bed must supply at least 0.70 N for 180 ms while separation exceeds 23 mm and the carton settles. | A dispatch records handoff at the measured dock. No downstream truck trip is simulated. |
| Shipping yard | Four 400 kg inbound pallets leave the deck for the receiving dock. Four other 400 kg pallets move from the apron onto the truck. Each needs at least 3,000 N support and 150 ms of measured settling. All four must stay supported and within 40 mm of their deck offsets through 7 m of travel, then settle at the departure coordinates. | Pallets translate on XYZ slides with rotation constrained. The truck follows a straight powered slide. The model does not verify steering, tire dynamics or tipping. |

### Author a batch

1. Bind one machine instance to its physical mount. `primary_link` names the body carrying the first joint. The other axes must belong to the same subtree. Each axis maps to a real position actuator and uses millimetres.
2. Set `project.json` position to the complete first axis vector. Pin the full sequence under `configuration.json` → `live_batch.steps`. All steps, including optional clearance targets, must fit the action limits and shared tick budget. This profile assumes uninterrupted availability. It supports up to 32 steps and 32 loads.
3. In `live_batch.loads`, bind each distinct lot and payload to a zero-based stage, driver axis, support body, destination and measured coordinates. An inbound `receive_material` creates one piece at the dock on confirmation. Reserve every outbound lot from the opening ledger. An optional `departure_mm` defers dispatch until the final carrier move.
4. Set positive tolerances, support, separation, velocity and dwell limits. Every accepted physics step updates the evidence. At the motion boundary the runtime evaluates each load separately. A common carrier must pass as a group. Only a stalled drive with measured payload contact against an authorized obstacle can request one clearance retry. Only the contacting obstacle axes move.

The viewer cannot issue an inventory verdict or replace a goal. The checkpoint includes the original inputs, the ordered requests, solver integration vector, reservations, journal and per-stage measurements in `inventory.batch.trace`. Reopening reconstructs the run and checks the evidence against fresh measurements before allowing continuation. A valid blocked result has `accepted: false` and `UNCONFIRMED`. Inspect both motion and inventory because a raised pusher can reach its goal without touching its carton.

### Migration checks

| Intervention | Expected evidence |
| --- | --- |
| Move barrier 2 into the line | At about 3.5 s carton 2 stalls near 65 mm with positive barrier force. Lift just that barrier and recover all ten cartons. |
| Limit the obstructing lift to ±0.001 N | Nine dock receipts. Carton 2 stays reserved after the failed retry. |
| Raise pusher 9 above its carton | Nine dock receipts. Carton 9 stays near 28 mm without driver contact. No lift is requested. |
| Block the first unload | No inbound receipts and no dispatches. All four outbound reservations remain. |
| Block the loaded truck | Four inbound receipts remain. All four outbound reservations survive the interrupted departure. |

The retired `yard_visit.py` and `verify_yard.py` staged eight separate solves. On the pre-migration build at `df550ed2`, eight individual moves completed and the obstructed first pallet timed out at tick 4,001. Those trials had independent clocks and credited each inbound move as a dispatch. The new yard keeps one clock and records receipts and outbound dispatches separately. The generic `--sequence` viewer regression now uses two small P1 inputs.

The [#123 mixed regression](physical-baseline.md) and its 33-carton archive retain their original virtual steps. The nine #124 trials still exercise the old task format for benchmark, cancellation and recording compatibility. The migration check compares all ten physical identities, dock outcomes, retained lots and X measurements in four shared cases. It also checks the first obstruction force, time and position. Different action dwells can change terminal ticks between the two controllers. Within each installed project, all three hosts must agree exactly.

## Reproduce renderer independence

With the [native engine and browser kit](../scripts/html/README.md) installed, run from the checkout on Linux. Use the matching version of the executable and live kit. The verifier needs Playwright with Chromium. Set `CHROME_PATH` only to select an existing Chromium executable.

```sh
export LD_LIBRARY_PATH="$BUNDLE/lib"
python scripts/portability/verify_projects.py "$BUNDLE/bin/forma-service" "$BUNDLE/runtime/live-kit" target/projects
```

Each adverse trial changes only MJCF geometry or an actuator force limit, renews the content pins and retains the original commands and predicates. The reference run has only the native binary, MuJoCo and data on its path. Adding the export kit must leave both native saves and the report unchanged.

Two isolated offline clients then start from the exact same checkpoint. The bare client receives only the worker, solver binaries, checkpoint and transfer identity. It cannot request a graphics context. The second opens the exported viewer, orbits while paused and must draw real WebGL geometry before and during the run. The test compares the WASM binaries, worker commands and initial and terminal feedback across the two clients. It checks terminal native observations and requires all three final archives to match byte for byte. Native reopens both browser saves. No client receives the native verdict as input.

The [execution workflow](../.github/workflows/execution.yml) publishes the projects, HTML, checkpoints and measurements in `renderer-independence`. The [distribution workflow](../.github/workflows/release-wheel.yml) checks both platform packages and reruns the three hosts against installed Linux inputs under `offline-html-linux-x86_64/projects`. Read `summary.md` for outcomes and `report.json` for hashes and rejection cases. Draw counts vary with the display. They never count toward success.

To reproduce the historical comparison after the live checks, keep the original benchmark directory separate from the project outputs.

```sh
python scripts/html/verify_physical.py "$BUNDLE/bin/forma-service" target/physical
python scripts/portability/compare_transfer.py target/physical target/projects
python scripts/html/audit_transfer.py fixtures/physical124/transfer-results.json.gz target/baseline-cartons.csv
diff -u fixtures/physical124/cartons.csv target/baseline-cartons.csv
```

The comparison writes per-carton differences and both obstruction measurements to `target/projects/migration.json`.
