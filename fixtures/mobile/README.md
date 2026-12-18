# P1.3 mobile deployment with static obstacle avoidance

This scale experiment starts with a pleated canopy kit and two separate stakes. The kit includes a fixed rear support, a guided front portal, a sill, forked feet and a fabric strip assembly attached at both ends. Both stakes start 10 mm into prepared pilot slots. All parts, three robots and a separate test jack exist at reset.

## Reproduce

Use the [native Linux build instructions](../../docs/physical-sandboxes.md) with MuJoCo 4.1.0. From the repository root, use fresh output paths.

```sh
python scripts/test_planar_travel.py
python scripts/servo_assembly.py target/release/forma-service fixtures/mobile /tmp/one-mobile --seed 0
python scripts/check_servo_assembly.py target/release/forma-service fixtures/mobile /tmp/mobile
```

Inspect report.json and session.json.gz in each output. The suite runs two successful orders and a fault injection. Every run must reproduce in a fresh native session.

## What moves

The center robot pushes the sill to spread the canopy from 100 to 460 mm. The feet slide around the shafts of the two stakes. Each side robot rolls into position and presses its stake head down by about 96 mm. After the tools and bases return, the jack pushes up on the sill. The load travels through the feet into the heads and shafts, then into the soil contacts.

- Each base has three translation degrees of freedom, fixed attitude and four passive ball casters. Force-limited X and Y position servos supply propulsion. The base can move sideways while maintaining tool orientation. This idealization omits wheel motors, heading changes and steering dynamics.
- Ten thin rigid strips with elastic, damped creases approximate an inextensible pleated fabric in one bending direction. The last strip is connected to the front batten at reset. There is no runtime attachment switching. This approximation omits transverse drape, stretch and tearing.
- Each passive stake can slide vertically without a depth stop or actuator. Two laterally compliant soil blocks press against the shaft. Coulomb friction resists insertion and extraction. Pilot guidance prevents tilting. This is a prepared soil model without fracture, excavation or a calibrated soil law.
- The portal moves along the deployment direction and can lift. Rear support installation and staking are outside this trial. The test covers the front edge and does not establish outdoor load capacity.

## Travel contract

The shared Python adapter reads the home pose and declared obstacle boxes from the native MJCF. Each planar carrier supplies two world-aligned slide axes, a docking point, allowed center bounds, conservative half extents including the tool, and a clearance margin in mm. No waypoints are stored in the fixture.

Before launching FormaRust, the adapter intersects travel bounds with joint command limits and expands each static rectangle by the carrier half extents plus 16 mm of clearance. Dijkstra search on the resulting coordinate grid minimizes travel distance, then turns. Search accepts up to 24 obstacles. A blocked endpoint or disconnected grid fails before dispatch. The report stores the computed approach paths in routes_mm. Departures reverse them.

Every leg requires native position feedback and measured XY arrival within 1 mm for 0.5 seconds. The adapter checks swept rectangles between recorded samples against the physical footprint and rejects observed obstacle contacts before crediting an operation. The extra planning margin absorbs tracking error. This check uses sampled data and does not guarantee continuous collision detection.

All three direct approaches intersect crates. To reproduce a different route, copy the fixture to a fresh directory and change only the X position of crate0 from 0.025 to -0.025 m in cell.xml. Run the single-trial command against that directory with the same seed. The center detour changes sides. The unit suite also widens that crate to seal the corridor.

Travel is serial and uses a known static map. Only listed world boxes participate in search. The model assumes fixed headings, independent working areas and open space for the tool stroke beyond each dock. Dynamic obstacles, live replanning and simultaneous traffic remain outside this trial.

## Reuse and acceptance

The [shared assembly adapter](../assembly/README.md) binds optional carrier axes to an operation. It executes guarded approach, stroke, withdrawal and departure phases. A declared tool requirement reserves a resource without consuming it. Here either press needs the opened kit. The unchanged FormaRust planner receives opaque identifiers and chooses the order. Only verified operations update the lot ledger. Travel parameters and test thresholds are fixture data.

The suite measures displacement from the opening observation and integrates sampled angular speeds. It checks travel of all three bases, all twelve casters, the portal, fabric and stakes. Native guards require engagement during pressing and separation on withdrawal. The proof requires at least 12 N at the jack, 1 N on each inner fork tine, 8 N normal compression on each soil face and bounded pose and depth for 0.5 seconds. It also verifies release. Removing contact between one stake and the portal must fail the proof even when both stakes appear seated.
