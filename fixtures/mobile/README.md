# P1.4 mobile deployment with a moving barrier

This scale experiment starts with a pleated canopy kit and two separate stakes. The kit includes a fixed rear support, a guided front portal, a sill, forked feet and a fabric strip assembly attached at both ends. Both stakes start 10 mm into prepared pilot slots. All parts, three robots and a separate test jack exist at reset.

## Reproduce

Use the [native Linux build instructions](../../docs/physical-sandboxes.md) with MuJoCo 4.1.0. From the repository root, use fresh output paths.

```sh
python scripts/test_planar_travel.py
python scripts/test_live_travel.py
python scripts/servo_assembly.py target/release/forma-service fixtures/mobile /tmp/one-mobile --seed 0
python scripts/check_servo_assembly.py target/release/forma-service fixtures/mobile /tmp/mobile
```

Inspect report.json and session.json.gz in each output. The suite runs two successful orders and a fault injection. Every run must reproduce in a fresh native session.

## Operate the barrier

Run the native session with operator prompts in a terminal.

```sh
python scripts/servo_assembly.py target/release/forma-service fixtures/mobile /tmp/operator --control -
```

Type `close` at the first prompt. Press Enter to hold that setting. Type `open` at the third prompt to retract the barrier while the center carrier continues around the opposite side. To compare with an unobstructed left detour, keep the barrier open from the beginning. End of input and unknown commands stop the trial. A command that would sweep through a reserved leg or parked robot is rejected.

For external control, pass a file path in place of `-` and atomically replace the file with one of the two command names. Without an operator source the fixture defaults to `close`. The physical slide starts open. The named command selects a bounded position target and the actuator moves concurrently with carrier travel. It never writes a body pose.

The controller polls once per leg. It waits for each native receipt before revising the next move. An operator cannot interrupt a stroke or an active leg. The default trial closes the barrier during the first leg and forces a route change before the second.

## What moves

The center robot pushes the sill to spread the canopy from 100 to 460 mm. The feet slide around the shafts of the two stakes. Each side robot rolls into position and presses its stake head down by about 96 mm. After the tools and bases return, the jack pushes up on the sill. The load travels through the feet into the heads and shafts, then into the soil contacts.

- Each base has three translation degrees of freedom, fixed attitude and four passive ball casters. Force-limited X and Y position servos supply propulsion. The base can move sideways while maintaining tool orientation. This idealization omits wheel motors, heading changes and steering dynamics.
- Ten thin rigid strips with elastic, damped creases approximate an inextensible pleated fabric in one bending direction. The last strip is connected to the front batten at reset. There is no runtime attachment switching. This approximation omits transverse drape, stretch and tearing.
- Each passive stake can slide vertically without a depth stop or actuator. Two laterally compliant soil blocks press against the shaft. Coulomb friction resists insertion and extraction. Pilot guidance prevents tilting. This is a prepared soil model without fracture, excavation or a calibrated soil law.
- The portal moves along the deployment direction and can lift. Rear support installation and staking are outside this trial. The test covers the front edge and does not establish outdoor load capacity.

## Travel contract

The shared Python adapter reads the home pose and declared obstacle boxes from the native MJCF. Each planar carrier supplies two world-aligned slide axes, a docking point, allowed center bounds, conservative half extents including the tool, and a clearance margin in mm. No waypoints are stored in the fixture.

Before launching FormaRust, the adapter intersects travel bounds with joint command limits and expands each static rectangle by the carrier half extents plus 16 mm of clearance. Dijkstra search on the resulting coordinate grid minimizes travel distance, then turns. Search accepts up to 24 obstacles. A blocked endpoint or disconnected grid fails before dispatch. The report stores the initial static paths in routes_mm. The travel array records the measured barrier center, updated plans, targets and simulation time for each dispatch. Both outbound and return routes are recomputed using the confirmed waypoint and current barrier position.

Every leg requires native position feedback and measured XY arrival within 1 mm for 0.5 seconds. The adapter checks swept rectangles between recorded samples against the physical footprint and rejects observed obstacle contacts before crediting an operation. The extra planning margin absorbs tracking error. This check uses sampled data and does not guarantee continuous collision detection.

The fixture reserves the moving barrier as an additional box. Only declared axis-aligned obstacles participate. The dynamic controller supports a single centered box on an X slide. It assumes open space for the tool stroke beyond the dock.

## Coordination

The host may stage the next two planner-selected carriers in one multi-axis dispatch when the inputs and tools are ready, drives are distinct and the inflated work areas are disjoint. It withholds inventory credit until each operation completes its own stroke, release and return. A changed plan or a staged robot leaving its dock stops execution. The press strokes remain serial. There is no shared-lane negotiation or autonomous adversary.

The fixture checks that the gate and a robot move together for at least 0.25 seconds, that both side robots move together for at least one second, and that the center carrier crosses from the left to the right. The evaluator computes overlap from sampled horizontal movement above 20 mm/s and rejects observed contacts with the gate or crates.

## Reuse and acceptance

The [shared assembly adapter](../assembly/README.md) binds optional carrier axes to an operation. It executes guarded approach, stroke, withdrawal and departure phases. A declared tool requirement reserves a resource without consuming it. Here either press needs the opened kit. The unchanged FormaRust planner receives opaque identifiers and chooses the order. Only verified operations update the lot ledger. Travel parameters and test thresholds are fixture data.

The suite measures displacement from the opening observation and integrates sampled angular speeds. It checks travel of all three bases, all twelve casters, the portal, fabric and stakes. Native guards require engagement during pressing and separation on withdrawal. The proof requires at least 12 N at the jack, 1 N on each inner fork tine, 8 N normal compression on each soil face and bounded pose and depth for 0.5 seconds. It also verifies release. Removing contact between one stake and the portal must fail the proof even when both stakes appear seated.

## P1.5 contested deployment

The optional match overlay replaces the moving barrier with a fourth mobile base and a free 600 g crate. Both teams use the same native clock, contact solver, 32 N propulsion limits and rolling base design. Red can hold or advance its bumper in a shared corridor. It has no actuator on the crate. The overlay supplies the available commands, geometry, scoring probes and 50 second deadline.

Use the same build as above and separate output folders for each trial.

```sh
python scripts/test_contested.py
python scripts/contested.py target/release/forma-service fixtures/mobile /tmp/reactive
python scripts/contested.py target/release/forma-service fixtures/mobile /tmp/reserved --protect
python scripts/contested.py target/release/forma-service fixtures/mobile /tmp/manual --control -
```

The local challenger estimates which available forward displacement maximizes shortest-path distance from observed carrier positions to public docks. It has access to the public geometry and active carrier set. It receives no blue waypoints or score probes. It breaks ties in favor of less movement. Blue either routes around current poses or uses `--protect` to reserve the potential sweep of the pushing robot and load from the start. Checkpoints, independent approaches and tool execution use the shared adapter.

The interactive command `advance` drives the robot forward. A subsequent `hold` returns it to its origin while leaving the passive crate in place. Hold from reset for a no-push control. Enter retains the current command. Operator commands override red at travel boundaries.

Blue wins if the verified build, load test and release finish by the deadline. Late runs continue to completion to measure recovery. Red wins for a verified late finish. A failed build, missing replay, absent push evidence after an advance or observed cross-team contact invalidates the match. The deadline is a simulation benchmark parameter. It is not a real-world safety or productivity target.

Inspect match.json for the winner, elapsed and wall times, peak sampled bumper reaction, displacement, first-contact-to-dock time and inference accounting. The generated world, native package, session and report are saved beside it. An autonomous red win here means delay by a single physical push. The fixture does not model unrestricted pursuit or theft of installed components.

### Optional model tactics

With FIREWORKS_API_KEY set, pass `--fireworks-model MODEL_ID` for two paid calls, one per team. Both receive anonymous opening geometry. Blue chooses current occupancy or a conservative reservation. Red selects a displacement command. The host validates the indices, then FormaRust plans operations and the adapter handles motion locally. Neither team sees the other's selection. These are opening tactics only. Invalid responses abort the model trial without a local substitute. Supply `--usd-per-million INPUT OUTPUT` for a cost estimate using the selected model's rates. Without rates, cost is unknown. The local policy uses no inference.
