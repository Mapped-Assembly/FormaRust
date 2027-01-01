# Run a workcell with or without a viewer

The [catalog](demo-catalog.md) distinguishes physical actions from recorded, virtual and scripted steps. The installed Rust command runs all projects below. The single-carton yard and rotary cell demonstrate individual moves. The ten-carton line and shipping yard run complete batches. The locator assembles and tests a fixture under load. The moisture study compares five paired water balances. The mill meters, cuts, wraps and ships a roll. The microquad stand assembles an 18-piece kit and tests it under load. The lab delivers three bottles and measures blue dye concentrations. The bracket cell qualifies two fasteners. Three gantry orders test package handling. The warehouse routes three pallets. The contention fixture splits a shared order between two competing machines.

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
"$BUNDLE/bin/forma-service" live project "$BUNDLE/fixtures/projects126/brackets" brackets-result --html "$BUNDLE/runtime/live-kit"
"$BUNDLE/bin/forma-service" live project "$BUNDLE/fixtures/projects126/gantry-brackets" gantry-brackets-result --html "$BUNDLE/runtime/live-kit"
"$BUNDLE/bin/forma-service" live project "$BUNDLE/fixtures/projects126/gantry-freight" gantry-freight-result --html "$BUNDLE/runtime/live-kit"
"$BUNDLE/bin/forma-service" live project "$BUNDLE/fixtures/projects126/gantry-shelter" gantry-shelter-result --html "$BUNDLE/runtime/live-kit"
"$BUNDLE/bin/forma-service" live project "$BUNDLE/fixtures/projects126/microquad" microquad-result --html "$BUNDLE/runtime/live-kit"
"$BUNDLE/bin/forma-service" live project "$BUNDLE/fixtures/projects126/lab" lab-result --html "$BUNDLE/runtime/live-kit"
"$BUNDLE/bin/forma-service" live project "$BUNDLE/fixtures/projects126/warehouse" warehouse-result --html "$BUNDLE/runtime/live-kit"
"$BUNDLE/bin/forma-service" live project "$BUNDLE/fixtures/projects126/contention" contention-result --html "$BUNDLE/runtime/live-kit"
```

The first command runs headlessly. The second runs headlessly and also writes `rotary-result/world.html`. Add the same `--html` option to the yard command to inspect a transfer. Open the HTML offline and choose **Resume**. Only the single-carton yard uses **Confirm transfer**. The production, warehouse, contention, lab, mill, microquad and batch projects advance and reconcile automatically. Open **Evidence** to inspect the journal and measured contacts. Save the result and compare it with `final.forma.zip`. Where available, **Run agent** selects a different control policy and may stop early. Replay cannot advance a checkpoint.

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

## Warehouse and shared stock

The [warehouse](../fixtures/projects126/warehouse) and [contention fixture](../fixtures/projects126/contention) both run with `verified_routing` and the `interactive-routing/1` checkpoint profile. Their five inputs pin a machine, one MJCF model, a scene instance and a `live_routing` plan. Both require `physics.interactive` and `inventory`. Each starts at the machine's neutral position and advances one continuous MuJoCo 4.1.0 world.

The [route observer](../crates/forma-core/src/execution/routing.rs) uses the shared position sequence. The [inventory journal](../crates/forma-core/src/factory/inventory.rs) arbitrates stock and tools. Inspect `inventory.routing.trace` for physical measurements, `stock` under the same key for quantities and accepted commands, and `conflicts` for rejected requests. The count in `held` covers all unfinished loads. Only `stock.reservations` counts active claims. Changing the camera or reopening a file never grants a claim.

### Outbound warehouse

The [scheduler example](../fixtures/factory/warehouse.json) specifies three shipments of eight housings, two receiving slots, one forklift and one dispatch resource. In the installed project each rigid 36 g assembly represents eight 3 g housings on a 12 g pallet. Three assemblies start on external staging racks. The warehouse journal opens empty. The fixture is a scale model with a rail-mounted fork, passive Y/Z pallet guides and fixed housing payloads. It does not simulate free steering, loose items or a truck trip.

1. The next arrivals fill the available dock slots. Arrival numbers also serve as earliest solver ticks. The two first infeed heads push together. The observer requires contact, a settled position on the dock and release before recording receipt.
2. The highest-priority admitted load gets the fork. Ties follow arrival then lot ID. The measured route can reserve at the dock. The independent inventory API still requires storage before reservation. Both paths require storage before shipment.
3. The fork indexes, approaches, lifts 10 mm and carries the load 145 mm. The same pallet must stay supported. The observer checks the actual force at the fork, separation from the dock and alignment with the carrier. Seating in the outbound bay requires release from the fork and a dwell on the bay supports.
4. Storage records the physical transfer. Dispatch requires confirmed fork withdrawal. The pallet remains in its outbound slot. A later load cannot replace it. The third infeed waits for space, then the next two deliveries repeat the cycle. The reference dispatch order is express, north, west.

### Two competing machines

The [inventory fixture](../fixtures/factory/inventory/contention.json) opens with 1,000 mg of steel, three inventory slots, two owners and one clamp. A single machine instance controls two banks of opposing pushers. A pre-segmented blank contains a 600 mg plate, a 250 mg washer and a 150 mg ring. Their compiled body masses must match the declared quantities. Each section can move horizontally and settle vertically. The model measures separation and delivery of existing pieces. It makes no claim about machining or fracture.

Both owners request the blank at the same tick and revision. The pinned order resolves the tie. The losing request reports `REVISION`, then a refreshed stock request reports `RESERVED`. Only the owner with a matching tool and lot claim may move a pusher. A spring-loaded shoe measures fixture engagement. The clamp must remain engaged during the push and withdrawal. The receiving bed must support the released piece and the clamp must reset before the split commits.

After the first split, the waiting owner claims the 400 mg offcut. A competing tool request returns `BUSY`. Releasing that whole-lot claim lets the two owners reserve 250 mg and 150 mg. Committing the washer carries the outstanding 150 mg claim onto the tail. Two extra operations compared with the [original transaction regression](../scripts/portability/contention.mjs) hand over that quantity and reacquire the shared clamp before the final stroke. All three outputs stay in stock. The original virtual concurrency and durability tests still exercise independent host races.

### Intervention checks

| Intervention | Required evidence |
| --- | --- |
| Raise north priority | North ships before express. All 24 pieces are accounted for. |
| Replace the fork saddle with a bare stem | A completed lift command earns no transfer. Two loads remain on the dock. |
| Reverse the competing request order | West wins first and the three output positions mirror the east-first run. |
| Raise the clamp head above the shoe | No steel moves or commits. The blank stays reserved. |
| Obstruct a carry or a push | A stalled drive and positive gate contact permit one clearance attempt. Only the gate target changes. Reopening at the jam must reproduce the uninterrupted final bytes. |
| Limit the obstructing gate's lifting force | The second stall ends the run with the affected reservation intact, without a dispatch or a split. |

The original factory and inventory demonstrations remain labeled as ledger regressions. Their virtual durations and host request order do not establish completion in the physical projects.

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

The mill, batch, microquad and lab observers count elapsed intervals between consecutive qualifying readings. The mill requires 100 ms for both stable completion and gate obstruction. At 3 ms per tick, 34 readings span 99 ms and 35 span 102 ms. An interruption starts a new window. The 250 ms axis dwell remains independent. In each mill trace row, `settled_ticks` and `jam_ticks` count readings. The corresponding `settled_first_tick` and `jam_first_tick` mark the beginning of each active window, which ends at the row's `tick`. An empty window has a null start.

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

## Manufacturing and gantry orders

The four projects embed the original [production orders](../fixtures/production) under `live_production`. At startup the Rust planner checks each proposed operation against projected stock, machines and available tools. The live inventory starts with the original lots. Each successful handoff consumes its reserved inputs once, retains the tools and records the output bodies and tick in `inventory.production.receipts`. A blocked run keeps the current reservation and previous receipts. Inspect `trace` for contact forces and positions, including physical changes that did not qualify for credit.

### Make two brackets

In [brackets](../fixtures/projects126/brackets), the press seats the bushing against the fixture plate. The feed indexes two blanks under the common jig. The rotating spindle must contact each core and drive it onto the scrap tray. A stalled spindle can still eject a core, so travel alone cannot qualify a bore. The millimetre positions are measured from MuJoCo bodies at 2 ms intervals.

The cell seats and keys two shoulder bolts. After the key withdraws, a collar must lift each blank through its bolt by at least 15 mm for 80 ms, clear of the bed. The cell returns each assembly to the bed and releases it. A successful run records five operations, two brackets, the reusable jig and two scrap cores. Weak press and quill drives, a stalled spindle and a narrowed second bolt foot test the four failure paths. The last case leaves one finished bracket.

The model uses guided bodies, a discrete core held by axial friction and a keyhole joint. It does not simulate chip formation, threads or cutting stresses.

### Move the three orders

The [shelter](../fixtures/projects126/gantry-shelter), [bracket](../fixtures/projects126/gantry-brackets) and [freight](../fixtures/projects126/gantry-freight) projects move 3, 5 and 10 packages respectively, counting repeated transfers. A gripper picks one body at a time, top first. Passive XYZ guides constrain package rotation. The 4 ms solver measures both jaw forces throughout travel, at least 35 mm of lift for half a second, then another half second of released, stationary support. Every stack must carry the expected weight within 0.02 N and settle within 5 mm of its target.

These trials measure handling of rigid markers. Operation names such as `cover`, `drill` and `wrap` describe the order. They give no evidence of shelter construction, machining or sealing. The interventions narrow an anchor, reduce friction and shorten a parcel. The short parcel still weighs the same but prevents the stack from reaching its required height. Only the three weighing receipts survive. A successful freight run retains the manifest and one spare checked parcel after dispatch.

## Guided assembly and proof lift

The [microquad](../fixtures/projects126/microquad) uses `verified_assembly` and checkpoint profile `interactive-assembly/1`. It runs in one MuJoCo 4.1.0 world at 2 ms per step. The only control writes are to 12 force-limited position actuators. Each of the 18 components keeps its original body throughout the run. No poses are reset, exchanged or welded after placement.

The [recipe](../fixtures/projects126/microquad/configuration.json) names the owner, stock, product, tools, support relationships, relative seat coordinates and full millimetre goals. Use a unique source and body ID for every input. The shared runtime checks that each gate opens once and only after the receiving part is present. The [compiled model checks](../crates/forma-core/src/physics/assembly.rs) verify slide directions, passive springs, contact masks and the path from the lift to the frame. Extra moving bodies, hidden supports, passive joint limits and direct lift contact with the frame invalidate this profile.

1. Start the control board on the bed. Check all 13 overhead parts against their gates. Release two 10-pin headers onto the board.
2. Open four spring pins. Drive four mounts inward against their return springs. Release the pins and withdraw the pushers. Each mount must stay aligned and press against its latch with both tools clear.
3. Withdraw the remaining gates in order. Gravity seats four motors, a foam pad, battery, holder and four handed propellers. Each part must descend, clear its gate and press on the intended support. The observer measures distance from the specified seat in the moving board frame.
4. Raise the common carriage 35 mm. Each shoe must supply at least 0.045 N to its mount and each mount must bear against the frame. The frame must rise at least 30 mm and all five bed contacts must clear. Lower the carriage and verify the bed supports the frame and mounts again with all shoes clear.

The [observer](../crates/forma-core/src/execution/assembly.rs) checks every step. Qualifying contact starts at 0.0007 N. The final 100 ms of each stage requires at least 51 consecutive samples with part speeds at or below 0.01 m/s. An installed part leaving its 0.6 mm seat tolerance or a latch losing retention after release permanently invalidates the trial. A seat can unload briefly during acceleration while still within tolerance. Its support must be present throughout each qualifying dwell.

Only a verified return commits a single lifecycle transformation from all 18 reserved pieces to one airframe with the same material counts. Inspect `inventory.assembly.trace` for the phase, motion receipt, settled sample count and first failing body. The proof row preserves each joint and seat reading under load after the carriage descends. A failure leaves the kit reserved at its measured poses, with no product or dispatch.

| Physical change | Stop tick | Observed result |
| --- | ---: | --- |
| Original fixture | 3,957 | 31.71 mm lift, 119 consecutive proof samples, 0.264 N minimum total load, 0.415 mm worst displacement after seating |
| Offset driver 2 | 1,069 | Contact occurs but mount 2 remains about 20 mm short |
| Shift the right header by 2 mm | 386 | The board supports the header outside its seat |
| Disable pin 3 contact | 1,752 | Mount 3 retreats after the pusher withdraws |
| Lower shoe 4 | 3,517 | Three shoes still lift the board past 30 mm. The fourth mount loses support |

The kit follows the December 16 reference pages `Microquad-Line.html` (SHA-256 `9ee4a7570de935f7138c2c800ee6d8390f483520832e85374dd0250430500952`) and `Microquad-MuJoCo.html` (`96dcdbac3a0dcb116a79230b41d1f152299c7bfb69cd877fb81f2322d92e16b6`). The latter staged separate transfers and fixed placed parts. This fixture keeps the 29.35 g kit, 65 mm motor spacing and alternating propeller types. The four latch pins add 0.80 g to the test load. It replaces the SCARA line with a single guided stand. Rigid bodies use selected frictionless contact boxes. The guides constrain rotation and lateral drift. This vertical proof tests the load path through the four mounts. It does not qualify independent retention of the gravity-seated parts under inversion, soldering, wiring, powered flight or production throughput.

## Blue dye lab

The [lab](../fixtures/projects126/lab) uses the same installed command, live checkpoint and viewer as the assembly stand. Its acceptance rule is `measured_assay`. The [configuration](../fixtures/projects126/lab/configuration.json) pins the three delivery routes, instrument bindings, method, stock, detector settings and retry permissions under `live_assay`. The project supplies data only. The `interactive-assay/1` profile requires an exclusive machine with position controls and inventory.

### What the run measures

1. One MuJoCo world advances in 4 ms steps. A force-limited rail, reach and fork carry S-17, S-18 and S-19 in turn. The 28 g bottles are passive, guided along Y and Z. A pickup needs lift and fork support. Losing contact during transport invalidates the handoff. A delivery needs receiver support, fork release and settlement within 1 mm. All delivered bottles must stay seated. The controller never writes bottle poses.
2. Each bench has five powered heads and five passive spring-loaded pistons. A pressure stroke needs contact, travel and settling. The reference setup requires at least 0.01 N and 45 ms of dwell. The runtime converts measured piston travel to milligrams at 100 mg/mm, rounded to the nearest milligram. A rejected draw still consumes stock. Only a separate drain stroke can move the contents of a cell to waste.
3. The benches run in parallel after delivery. Each uses a blank, three standards at 2, 4 and 6 mg/L, an independent 3 mg/L control and three draws from its sample. Each charge must be 2,000 ± 20 mg with the prescribed component masses. The calibration needs R² ≥ 0.995. The control must recover within 5%. All three estimates must fall inside the calibration range with relative standard deviation ≤ 2%.
4. Inspect `inventory.assay.trace` for custody, measured strokes, forces and dwell. Each bench links its readings to aliquot IDs and lifecycle revisions. Stock plus cell contents plus waste must equal admitted mass. A blocked bench retains its sample reservation. Other benches can finish, but the project only passes when every sample qualifies.

Bottle dynamics and piston contacts come from MuJoCo. Bottles retain a fixed inertial mass. The liquid ledger assumes equal density, ideal mixing and full evacuation on a qualifying drain. The 630 nm absorbance calculation uses a linear response and seeded noise. The model excludes fluid dynamics, optical hardware and real instrument validation.

### Comparison with Forma Lab Floor

The historical offline page `Forma-Lab-Floor.html` (SHA-256 `024ef7d6d5f981fb0b00acae9c857819f75c475d3b1e8255525814033f58d234`) timed a mobile courier and attached the sample to the moving display. The shared project uses a guided carrier and a common cycle for the three benches. The [verifier](../scripts/portability/lab_evidence.py) compares the original seeded results, refits the calibration independently and checks the physical and inventory evidence.

| Case | Verified samples | Expected observation |
| --- | ---: | --- |
| Clear | 3 | Means of 4.360181, 2.673701 and 5.125895 mg/L. The three drains collect 48,000 mg in total. |
| Mixed, retries authorized | 3 | A detector offset fails the first control at UV-02. A 4 mm larger gap at UV-03 produces a 1,600 mg sample draw. Re-zeroing and a fresh control change the UV-02 mean to 2.676556 mg/L. A measured shortfall increases the sample command from 22 to 26 mm. Waste reaches 51,600 mg. |
| Same faults, retries disabled | 1 | UV-02 and UV-03 stay on hold. Both rejected charges reach waste. Total waste is 37,600 mg. |
| Missing control | 2 | UV-01 holds before drawing liquid. UV-02 and UV-03 finish independently. |
| Missed pickup | 0 | The lowered fork completes its motion without lifting S-17. No liquid is charged. |
| Blocked drain | 2 | UV-01 retains 2,000 mg in its cell with no waste credit. |

The original independent pause and resupply controls are outside this migration. The shared viewer pauses the whole world. A pinned policy permits at most one simulated detector reset and one short-draw correction per bench. A missing lot stays on hold.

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

Add `--production-only` for the four orders and seven interventions. The verifier also reopens the second bracket under proof load and a freight package in transit on all three hosts. It compares each resumed save with the uninterrupted result and challenges invalid bindings, dispatches and altered recordings.

Add `--routing-only` to run all ten warehouse and contention cases, including the two live jam continuations and negative checks for altered hardware, claims and evidence.

Add `--lab-only` for the six lab cases. The mixed run also stops at tick 3,526 with 1,600 mg in the UV-03 cell. All three hosts must reopen that checkpoint, account for the rejected fill exactly once and match the uninterrupted final save.

Add `--microquad-only` for the five assembly cases. The verifier interrupts the proof at tick 3,423 with 25 load samples and no committed output. All three hosts must continue to the uninterrupted final bytes. It also challenges altered hardware, commands, inventory and saved evidence.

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
