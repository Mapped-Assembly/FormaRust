# Continuous mesh clearance

[Issue #363, M2](https://github.com/Mapped-Assembly/FormaRust/issues/363)
adds a read-only check for one physical segment of a [protected scene](non-penetration.md).
It starts by validating the initial fit. A successful result covers every active
pair throughout the declared interpolation. It never commits an edit or advances
the physics engine.

Use the [clearance inspector](non-penetration-inspection.md) to select the
limiting surfaces in Studio or open a protected sweep in standalone HTML.

## Reproduce the plate crossing

The [complete input](../fixtures/non-penetration/rotating-plate.json) turns
a forearm box from −30° to +30° about Z. The required clearance is 2 mm.
Both endpoints clear the plate. The command prints the blocking witness and
returns a nonzero status.

```sh
cargo run --locked -p forma-service -- verify-sweep < fixtures/non-penetration/rotating-plate.json
```

To verify full travel, change the plate's X translation to 0.015 m.

```sh
jq '.scene.instances[1].transform.translation_m[0] = 0.015' fixtures/non-penetration/rotating-plate.json |
  cargo run --locked -p forma-service -- verify-sweep
```

| Plate shift | Independent prediction |
| --- | --- |
| 0 mm | The first clearance limit is at 0.2203326066435 of the motion. |
| +7.5 mm | The midpoint clears by 2.5 mm but an earlier part of the turn violates the gap. |
| +15 mm | The minimum gap is approximately 9.334072 mm. |

The [M0 oracle](../crates/forma-core/tests/aegis363/sweep.rs) solves the
support function analytically. The production solver consumes triangles and
transforms. Tests compare its bracket and witness against that independent
solution, including the safe side of the bracket. A separate test moves the
original Pilot 01 forearm face through its chest witness on a controlled
translation. The original Aegis inputs remain negative evidence.

For articulated meshes already posed in world millimetres,
`non_penetration::sweep::verify_shell_sweep` takes ordered triangle endpoints,
shell radii and a conservative per-shell bound on deviations from the chord.
The caller supplies stable vertex correspondence and all protected pairs.
This API uses the same BVH, work limits and clearance predicate, checks stationary
pairs and allows no contact exemptions. It returns per-rule work only on
success. It covers open shells without solid containment or scene mutation.
See the [corrected Aegis gait](../fixtures/aegis363/GAIT.md) for a complete
example with curved rigid motion, blended skin and a second verifier.

## Check a demo before export

Use `non_penetration::sweep::verify_complete_shell_sweep` when every
distinct shell must stay apart. A selective sweep can verify arm–back and
chest–back while missing an arm–chest crossing. The complete check reports
the first missing pair in lexical order in `details.surface_ids`.

1. Take the inventory of shell IDs and triangle counts from the physical
   assembly before posing or hiding meshes. Include backing and skin. Pin
   the source geometry separately since face counts cannot detect a
   same-size substitution or an object omitted from both inputs.
2. Check the starting pose, then call
   `verify_complete_shell_sweep(&inventory, &shells, &rules, minimum_gap_mm)?`
   for each closed interval. Include one rule per unordered pair. Supply
   thickness and motion error in the shell data. Every rule must require
   at least the chosen positive floor. Keep the last verified state on
   a missing binding, obstruction or unresolved interval.
3. Bind the proof to the geometry and commands used in playback. Before
   writing the viewer, reject gaps in time, absent pairs and incomplete
   triangle products. Test a removed rule and a crossing between clear
   endpoints. For intentional contacts, document the specific interface
   and use a separate contact-aware guard.

[The Aegis gait](../crates/forma-core/tests/aegis363/gait/neighbors.rs)
checks all 153 pairs at a 2 mm floor for each locked or partial suit.
[Installation](../scripts/aegis363/assembly.py) uses a separate panel–stop
guard and accounts for the remaining pairs against the current rack.
A whole-stroke box separation counts once. Subdivided sweeps count the
full face product per span. Locking replaces the two halves with their
combined face count. These work checks validate the native record, and
the native solver remains responsible for measuring clearance.

## Author a segment

Rust callers use `Scene::verify_sweep(&request)`. The CLI reads a JSON
object with `scene` and `request`. The browser calls
`scene.verify_sweep(JSON.stringify(request))` and parses the JSON result.
The same scene can display a diagnostic sample through `sample_sweep`
with the request and a fraction from 0 to 1. A diagnostic pose may collide.
It retains the starting revision and must never be treated as an edit receipt.

| Request field | Contract |
| --- | --- |
| `scene_revision` | Exact starting scene revision. The current phase, hierarchy, units and active feature permissions remain fixed. |
| `interpolation` | `linear_xyz` interpolates local translation in metres and each unwrapped intrinsic XYZ angle in degrees. A 360° channel traverses a full turn. |
| `frames` | Array of `{id, end}` for moving instance or region frames. Each end is a complete scene transform. Other frames retain their local poses and inherit ancestor motion. |
| `deformations` | Optional array of `{surface_id, start_revision, end_revision, features}`. End features replace the starting features in the surface pin. Keep feature IDs, triangle order and corresponding vertex order. Interpolate local vertices before applying the attachment and hierarchy. |
| `errors` | Optional array of `{surface_id, revision, tessellation_mm, distance_field_mm}`. Declare worst-case bounds valid over the whole interval. Omitting an entry designates the supplied triangles as the exact protected geometry. |
| `max_queries` | Optional lower limit on time-local triangle queries, capped at 250,000 across all active rules. |

A deforming pair needs at least one explicit shell morph. Rigid pairs cannot
silently change vertices. A quadratic Bernstein bound on the oriented area
rejects possible interior triangle collapse. Deforming closed solids and
topology changes are unsupported. The caller owns surface completeness,
vertex correspondence and the validity of supplied error bounds. The
verifier accepts no proxy-only pass or inferred renderer track. For playback,
use the same interpolation or submit the actual motion as separately bound
segments. The Aegis control viewer uses θ = (u − 0.5)π/3. Its recorded
pilot samples do not specify a continuous IK trajectory.

## Verification and failure behavior

1. The static fit validates pins, solid topology, containment and thickness.
   Each frame contributes to conservative speed and acceleration bounds.
   For a point at radius at most r, incoming speed v and acceleration a,
   a rotation with summed absolute channel rate ω contributes
   2ωv + ω²r to a. Outgoing speed is bounded by v + ωr plus the translation
   rate. Rates are per normalized time, in radians and millimetres.
2. Each BVH leaf encloses the endpoint chord padded by a/8 and a second
   enclosure around the midpoint padded by v/2. Their union also includes
   the source error and a numeric guard. Only strict separation prunes a
   pair. Nodes split deterministically at the median.
3. For each surviving triangle pair the midpoint proximity query proposes
   a separating axis. Project every vertex at both ends. Over an interval
   of width h the deviation from each chord is bounded by ah²/8. Both
   bodies' error bounds and shell radii count. A separate midpoint speed
   bound must also establish separation. A direct monotone translation to
   or from the origin plane permits exact endpoint equality when the
   declared interface and gap allow it.
4. Subdivide unproven intervals left first. A block requires an actual
   violating sample within 10⁻⁵ of the certified prefix. When rules limit
   travel together, report the earliest witnessed violation and the minimum
   certified fraction across rules. Four static replays of the accepted
   prefix can veto clearance. Samples alone cannot grant clearance.

Only `verified` sets `path_verified` and exits the CLI successfully.
`blocked` includes the safe fraction, bracket, rule and world-space feature
witness at the upper bound. `unresolved` grants zero travel. Invalid inputs,
stale bindings and unsupported geometry return a structured error.
Ambiguous tangencies, including some moving solid contacts, can remain
unresolved. Each query permits up to 2 million node visits, 250,000 candidate
pairs and 32 subdivision levels. The numeric domain uses a 10⁻⁶ mm guard,
a conservative 1,000 m radius bound, 64 frames including the attachment and
3,600° of aggregate absolute Euler channel values along a chain.

The existing sampled trajectory preview keeps its original evidence level.
See [guarded runtime commits](non-penetration-runtime.md) for step execution and rollback.

## Tests

```sh
cargo test --locked -p forma-core --lib non_penetration
cargo test --locked -p forma-core --test shell_sweep
python3 scripts/aegis363/test_sweep_evidence.py
cargo test --locked -p forma-core --test sweep --test aegis363 --test non_penetration --test trajectory
cargo test --locked -p forma-service --test sweep
bash scripts/build-browser.sh
node scripts/aegis363/check-fit.mjs
```
