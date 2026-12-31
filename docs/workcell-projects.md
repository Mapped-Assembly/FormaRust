# Run a workcell with or without a viewer

The [catalog](demo-catalog.md) distinguishes physical actions from recorded, virtual and scripted steps. Seven projects share the installed Rust command. The single-carton yard and rotary cell demonstrate individual moves. The ten-carton line and shipping yard run complete batches. The locator assembles and tests a fixture under load. The moisture study compares five paired water balances. The mill meters, cuts, wraps and ships a roll.

## Run from the extracted workspace

From the directory containing `forma-demo`, use a new output directory for each invocation. No running service, browser, model, Python interpreter or legacy application is needed for the native run.

```sh
BUNDLE="$PWD/forma-demo"
"$BUNDLE/bin/forma-service" live project "$BUNDLE/fixtures/projects126/yard" yard-result
"$BUNDLE/bin/forma-service" live project "$BUNDLE/fixtures/projects126/rotary" rotary-result --html "$BUNDLE/runtime/live-kit"
"$BUNDLE/bin/forma-service" live project "$BUNDLE/fixtures/projects126/transfer-line" line-result --html "$BUNDLE/runtime/live-kit"
"$BUNDLE/bin/forma-service" live project "$BUNDLE/fixtures/projects126/shipping-yard" visit-result --html "$BUNDLE/runtime/live-kit"
"$BUNDLE/bin/forma-service" live project "$BUNDLE/fixtures/projects126/locator" locator-result --html "$BUNDLE/runtime/live-kit"
"$BUNDLE/bin/forma-service" live project "$BUNDLE/fixtures/projects126/moisture" moisture-result --html "$BUNDLE/runtime/live-kit"
"$BUNDLE/bin/forma-service" live project "$BUNDLE/fixtures/projects126/mill" mill-result --html "$BUNDLE/runtime/live-kit"
```

The first command runs headlessly. The second runs headlessly and also writes `rotary-result/world.html`. Add the same `--html` option to the yard command to inspect a transfer. Open the HTML offline and choose **Resume**. Only the single-carton yard uses **Confirm transfer**. The mill and batch projects advance and reconcile automatically. Open **Evidence** to inspect the journal and measured contacts. Save the result and compare it with `final.forma.zip`. Where available, **Run agent** selects a different control policy and may stop early. Replay cannot advance a checkpoint.

A valid physical failure exits normally. Read `accepted` in `result.json` before counting success. A rejected input exits with an error before publishing results.

| Output | Meaning |
| --- | --- |
| `start.forma.zip` | Tick zero with pinned inputs and the selected goal, program or study. The browser receives these bytes. |
| `final.forma.zip` | Native solver state and evidence after the decision, including action history and inventory where applicable. A compatible host can inspect the archive using `forma-service live inspect`. |
| `result.json` | Project and checkpoint hashes, terminal tick, measurements, acceptance and the applicable motion, program or study evidence. |
| `world.html` | Optional #118 offline export of the start checkpoint. Each live run makes its own measurements. |

## Position and transfer projects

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

## Metered textile mill and packaging

The [mill](../fixtures/projects126/mill) is a five-file workcell. It uses `measured_process`, `per_axis` and a complete first position. The [configuration](../fixtures/projects126/mill/configuration.json) pins one owner, a material recipe, station tolerances and a bounded series of goals in millimetres and degrees. The shared controller uses the same position actions as the batch projects. There is no additional executable or playlist of independent solves.

MuJoCo advances one continuous world at 3 ms per tick. Two pressure heads drive a passive horizontal spindle by friction. The spindle rides a skid free to slide along the line and settle vertically. A pusher moves it to the wrapper and then onto a pallet. Contact tracks on the drum axes use spherical cross sections with the rolling radii of the displayed cylinders. Before motion the runtime checks radii, web width, axis directions, passive joints, actuator force limits and the absence of welds and tendon drives against the compiled model.

| Witness | Effect in `inventory.process.ledger` |
| --- | --- |
| Feed under pressure and at least 95% matching passive roll travel | Meter yarn by the signed drum travel under contact. The opening lot and aggregate linear density bound consumption. |
| Cutter contact on the settled roll | The blade's transverse position relative to the roll sets retained width. Convert the consumed yarn into cloth and trim. An unqualified cut writes scrap and stops the line. |
| Pusher contact and supported arrival at the wrapper | Permit film application. The smaller of contact-qualified draw and measured passive winding bounds applied film. Spun film without pressure becomes offcut. |
| Supported arrival at the packing position and sustained platen pressure | Apply the label, form the carton and record the roll inside. Unconfirmed closure keeps the unfinished roll and unused packaging reserved. |
| Supported release and carriage | Load the carton onto the pallet only after pusher and platen release. Require uninterrupted support and bounded relative drift through settled arrival at the dock. Only then record transport and dispatch. |

The driven feed drum meters the web. Passive roll travel is a coupling check with a 5% shortfall allowance. Film credit is more conservative because film can leave the spool without reaching the roll. Length and width round to the nearest millimetre. Retained mass rounds to the nearest milligram and trim takes the exact residual. The yield denominator is consumed yarn. The spool balance distinguishes drawn film, applied film, offcut and unused stock. `ledger.lifecycle` records the input sources, ticks, operations, material transformations, packaging ancestry and destination. A failed trial retains the work actually performed.

A retry requires a position timeout with sustained pusher and gate contact, a stationary skid short of its destination and a lagging pusher. The only permitted change to that goal is raising the gate. A second failure or an unrelated obstruction stops the run. The `interactive-process/1` checkpoint replays pinned motion and rebuilds the evidence and inventory before accepting a resume or fork. Inventory inspection is read-only.

This is a bulk material model at fixed roll radius and inertia. It measures machine contact and transport. It estimates conversion from aggregate density, cut width and winding. It does not resolve yarn interlacing, cloth deformation, blade fracture, film stretch, adhesive strength, individual carton folds or label placement. The carton and label are material transactions conditioned on closure pressure. The prior [scheduler](../fixtures/factory/mill.json) and [event trace](../fixtures/lifecycle-mill.json) remain compatibility examples and supply no acceptance evidence.

### Mill reference runs

The installed reference meters 4,990 mm of web at 1,000 mg/mm and retains 392 mm of a 400 mm width. The resulting 4,890.2 g of cloth and 99.8 g of trim account for 4,990 g of yarn. Another 10 g remains unconsumed. Of 6,000 mm of film, 1,986 mm reaches the roll, 14 mm becomes offcut and 4,000 mm remains on the spool.

| Physical intervention | Terminal tick | Measured result |
| --- | ---: | --- |
| Clear line | 4,195 | One pallet dispatched with 98% cloth yield |
| Lower the gate into the skid path | 5,227 | Stall at tick 4,035, successful retry at tick 4,384 and one shipment |
| Also disable the lift by limiting force | 5,302 | Second stall, wrapped work and packaging reserved |
| Obstruct the transfer with the closer | 4,035 | Timeout without gate contact, no retry |
| Move the blade inward to retain 375 mm | 1,421 | 4,990 g rejected as scrap, spool untouched |
| Raise the film head out of reach | 2,624 | 2,000 mm of offcut and no application |
| Raise the closer out of reach | 3,497 | Wrapped work held, no label or carton consumed |
| Increase pallet servo gain | 4,171 | Support falls to zero. Even though contact returns and the skid reaches 1,839.89 mm, the pallet stays reserved. |

## Assembly and material trials

Both [#124](https://github.com/Mapped-Assembly/FormaRust/issues/124) trials use the same project command, ZIP inventory and live controls. Neither accepts an additional position goal. **Step** advances one solver tick. **Resume** advances to the measured boundary and **Reset** reloads the embedded checkpoint. **Inspect** shows measurements and assumptions. **Evidence** includes the complete decision record. No agent or recorded replay is required or enabled.

### Assemble and proof-load the locator

The [locator project](../fixtures/projects126/locator/project.json) pins a canonical machine configuration, requires `physics.interactive` and uses `proof_load`. Its `live_program` declares the `locator-v1` protocol and an ordered recipe of Cartesian targets in scene metres, gripper actions and bounded waits in seconds. The `interactive-program/1` checkpoint contains the original workcell inputs, executed actions, program progress and MuJoCo integration state. The program owns dispatch until termination.

The model is a calibrated XYZ gantry with a fixed bed, two free stops, an existing free spacer and a routed spring. It tests placement and retention of the stops and alignment of the spacer. It does not manufacture the spacer. The runtime validates the compiled slides and cable against the [load specification](../fixtures/production/locator/load.json). A single MuJoCo 4.1.0 world advances every 2 ms, including during releases, withdrawal and settling. The observer samples at 20 ms intervals and action boundaries. It checks 0.5 s of released seating, then measures alignment, support, contact and load across 31 samples spanning 0.6 s.

| Intervention | Ticks | Peak X error | Verdict at 2.2 mm |
| --- | ---: | ---: | --- |
| Place both stops and withdraw | 21,152 | 2.062 mm | Passed |
| Omit the second placement, leaving its stop loose | 11,196 | 23.625 mm | Failed |

The verifier removes steps 11 through 20 (zero-based) from a copy of the recipe and renews the configuration pins. The model, starting poses and proof load stay fixed. The unloaded right socket lets the spacer move far enough to unload the spring. The observer retains that overtravel as failure. Insufficient evidence produces an inconclusive verdict and earns no acceptance. Reopening reruns the pinned program through the saved tick and checks its measurements, requests and solver state before continuing.

### Compare covered and uncovered water storage

The [moisture project](../fixtures/projects126/moisture/project.json) requires `eco.retention` and uses `retention_gain`. It pins the raw bytes of `scene.json` and `retention.json` by SHA-256. EcoIR validates the bound medium, horizontal area, initial water, capacity, daily inputs and transmission factors. A tick is one prescribed day. For every cover, the paired beds start at 255 L and receive the same rainfall and irrigation. Each daily ledger balances starting storage plus inputs against ending storage, excluded rain, overflow, drainage and evaporation.

| Synthetic cover | Covered minus uncovered after day 7 | Meets 20 L gain |
| --- | ---: | --- |
| Nominal | +46.53 L | Yes |
| Less evaporation | +61.25 L | Yes |
| More evaporation | +17.49 L | No |
| Rain exclusion | −13.65 L | No |
| Full transmission | 0.00 L | No |

The project's `scenario` selects the overall decision, initially `nominal`. All five cases remain visible, including failures. Changing the selection to `rain-exclusion` produces a rejected project with the same underlying daily balances. No verdict is available before day seven. The chart displays paired volumes, with one common scale based on saturation. Its bars have no role in the model.

The `eco-retention/1` profile runs the same [EcoIR](ecoir.md) equations as `eco-evaluate`. No MuJoCo world is instantiated for this model. These synthetic sensitivity cases lack measured calibration or field validation. The model excludes plant uptake, lateral flows and return flows. The terminal `result` carries the original assumptions and the full EcoIR report. Reopening recalculates each completed day from the pinned inputs and compares the complete saved ledger and decision.

### Resume outside the browser

Use new filenames for saves. This example pauses on day three and compares the resumed checkpoint to the uninterrupted run.

```sh
"$BUNDLE/bin/forma-service" live resume moisture-result/start.forma.zip 3 day-three.forma.zip
"$BUNDLE/bin/forma-service" live inspect day-three.forma.zip
"$BUNDLE/bin/forma-service" live resume day-three.forma.zip 4 day-seven.forma.zip
cmp day-seven.forma.zip moisture-result/final.forma.zip
```

## Reproduce renderer independence

With the [native engine and browser kit](../scripts/html/README.md) installed, run from the checkout on Linux. Use the matching version of the executable and live kit. The verifier needs Playwright with Chromium. Set `CHROME_PATH` only to select an existing Chromium executable.

```sh
export LD_LIBRARY_PATH="$BUNDLE/lib"
python scripts/portability/verify_projects.py "$BUNDLE/bin/forma-service" "$BUNDLE/runtime/live-kit" target/projects
```

Add `--mill-only` for the mill, including gate recovery, a failed lift, an unrelated stop, a narrow cut, lost film contact, missed closure and a slipping load. The verifier resumes and forks at the observed jam and challenges modified receipts and early dispatch. Add `--trials-only` to limit the run to the two locator cases and both cover selections. The transfer controls change only MJCF geometry or an actuator force limit, renew the content pins and retain the original commands and predicates. The reference run has only the native binary, MuJoCo and data on its path. Adding the export kit must leave both native saves and the report unchanged.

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
