# Aegis 11 · corrected locked suit

This is the **corrected fit** row of [#363](https://github.com/Mapped-Assembly/FormaRust/issues/363).
The [original](README.md) still fails at rest and at its saved crossing phases.
Both pilots now pass those same poses and the entire prescribed motion with a
fixed recut of the armor. The pilot geometry and motion commands are unchanged.
See [partial assembly](ASSEMBLY.md) for the cut halves and support handoff.

## Reproduce

Use stable Rust and Python 3.10 or newer from the workspace root. The full run
uses the release profile because it checks over 76 billion possible face pairs
before pruning. The ordinary debug suite covers the saved poses, error bounds,
frozen arm and between-tick negative controls. Rust core CI runs both.

```sh
cargo test --locked -p forma-core --test aegis363 --test shell_sweep
export AEGIS363_GAIT_OUT="$PWD/target/aegis363"
cargo test --release --locked -p forma-core --test aegis363 -- --exact gait::corrected_both_pilots --nocapture
python3 scripts/aegis363/gait.py "$AEGIS363_GAIT_OUT" "$AEGIS363_GAIT_OUT/gait.html"
```

Open `gait.html` offline or download the `aegis363` CI artifact. Select a
pilot and jump to Walk, Sprint or the deepest Squat. The timeline selects
recorded frames. A software depth buffer renders the installed plates, arm
region and a slate torso liner. The overlay switch affects display only.
The browser replays native results and never grants motion approval.

## What changed

[The fit generator](../../crates/forma-core/tests/aegis363/gait/fit.rs)
works in bone coordinates, before posing. It uses the [frozen inputs](SHA256SUMS)
and all 17,528 source armor triangles. All 17 units are cut on their
physical split planes before fitting. A partition test accounts for each
source triangle. At lock each unit uses its front stream followed by its rear
stream, once. The installation test compares that exact ordered geometry
in world coordinates to the first standing pose of the locked gait. The
two pilots have 22,556 and 22,596 armor triangles after clipping.

The previous fit from [#381](https://github.com/Mapped-Assembly/FormaRust/pull/381)
is a negative control. Seven pairs of triangles still cross at rest in that
version. Both pilots have pelvis–spine, chest–collar and collar–helmet
intersections. Pilot 01 also has a spine–chest crossing. The test checks
the actual open edge and face interiors before applying shell thickness.

The three torso mounts remain fixed as in #382. Here x and y
are bone coordinates in mm and d is the signed depth from the child split
along local +Z. Bracketed factors give Pilot 01 and Pilot 02 respectively.

| Plate | X | Y | Z |
| --- | --- | --- | --- |
| Spine front | [0.90, 0.765]x | 0.28y + 212 | 207 + 0.24d |
| Spine rear | [1, 0.85]x | 0.70y + 42 | −104 + 0.35d |
| Chest front | [0.54, 0.468]x | 0.38y + 185 | 213 + 0.35d |
| Chest rear | [0.90, 0.72]x | 0.95y + 62 | −183 + 0.35d |
| Collar front | x | 0.32y − 62 | [110, 130] + 0.24d |
| Collar rear | 0.82x | 0.55y − 30 | −132 + 0.30y + 0.30d |

### From the standing fit to a moving suit

The mounts from [#382](https://github.com/Mapped-Assembly/FormaRust/pull/382)
left the limbs, pelvis and helmet untested against the complete skin. A
negative regression preserves eight actual pelvis and helmet crossings
on the two pilots. The full suit uses the same 17 bone frames and the same
26,756 skin triangles. No skin vertex or weight is adjusted to improve a gap.

For the other 14 units, first place the source halves in the standing frame.
The shoulders retain the previous 0.80 radial cut about the upper arm
before this step. Apply the fixed affine cuts in
[limbs.rs](../../crates/forma-core/tests/aegis363/gait/limbs.rs) and
[fit.rs](../../crates/forma-core/tests/aegis363/gait/fit.rs) in millimetres.
The boots follow the toe slope. Separate bands leave room at the ankle,
knee, wrist and elbow. Shallower front thigh plates and a higher rear helmet
rim clear the spine and collar through deep flexion. Transform each point
back to its bone once and check the round trip. All subsequent posing uses
that fixed geometry, including the recalculated radius for the chord bound.

The plates have visible space at the joints, sides and abdomen. This fit
tests clearance and kinematic attachment. Protective coverage, plate strength
and the design of mechanical fasteners remain outside the test.

## Commands and scoring

[The sequence](../../crates/forma-core/tests/aegis363/gait/sequence.rs)
starts at rest. Time is in seconds and sampled at 45 Hz.

| Time | Command |
| --- | --- |
| 0.00–0.40 | Stand to first walk pose |
| 0.40–2.72 | Two walks at 1.16 s per cycle |
| 2.72–3.12 | Transition to sprint |
| 3.12–4.60 | Two sprints at 0.74 s per cycle |
| 4.60–5.00 | Stop |
| 5.00–5.20 | Hold stand |
| 5.20–7.20 | Squat to full depth at 6.20 and return to stand |

The test chooses 18-tick smoothstep transitions, a nine-tick hold and a
90-tick squat. Walk and sprint each close on an exact two-cycle boundary
with a final 0.4 or 0.6 tick respectively. Each pilot has 326 poses. The
source IK, joint frames, 100 mm per unit, original scales, 0.5 phase offset
and [M0 reach and flexion targets](../../crates/forma-core/tests/aegis363/pose.rs)
apply to the accepted samples. The tolerance is 1e-8 scene units or radians.
Pelvis drops are 458.364088 and 406.18881628 mm. A frozen arm fails.
Per-step absolute rotation stays below 0.025 rad on units 0–4, 0.18 rad
on either arm and 0.32 rad on the legs. These are command limits.

## Proof and scope

The initial pose and every closed time interval require two successful checks.
Units 8–10, 14–16 and all 9,892 unmasked arm-influenced triangles (group 17,
including mixed shoulder weights) each face spine 1, chest 2 and collar 3.
The [additional 18 rules](../../crates/forma-core/tests/aegis363/gait/neighbors.rs)
pair the three torso units with each other and with the pelvis, helmet,
two thighs and 3,316 central liner triangles (group 18). The two disjoint
skin groups use the same conservative motion envelope. The free material
gap must exceed **2 mm**. Armor has 0.5 mm radius on each side and skin has
zero radius. None of these 39 pairs permits contact. Other pairings, dynamic
loads and unrestricted user motion are outside this result.

Between frames, translate the pelvis linearly, interpolate each absolute
rotation by shortest-arc SLERP, reconstruct bone origins at fixed bind lengths
and apply original skin weights. Over normalized time a rotated offset of
length r and angle θ deviates from its endpoint chord by at most rθ²/8.
Sum these terms down the parent chain including the vertex offset. Bound
skin by the largest contributing bone envelope times 1.000001 after checking
nonnegative weights and their sums. The implementation pads angle and
position bounds for rounding. The test also samples the actual curved path
against the envelope.

1. [The shared shell sweep](../../crates/forma-core/src/non_penetration/sweep/shell.rs)
   uses the M2 swept BVH, triangle queries, thickness and interpolation
   errors on both sides. It checks static bodies explicitly.
2. [A second checker](../../crates/forma-core/tests/aegis363/gait/independent.rs)
   builds a separate hierarchy in source order. It projects synchronized
   endpoint differences on fixed axes. The minimum over all corner differences
   bounds the whole triangle pair throughout the interval. It subtracts both
   errors, material radii and a rounding allowance. It can stop refining
   above 12 mm. Reported values are lower bounds, rounded down.

If either proof fails, bisect the same joint path and retry both children.
Failure at depth eight fails the test. Every original tick must be covered
without gaps. The trace records each accepted interval, motion errors, the 21
arm bounds in `gap_order`, the 18 named bounds in `neighbors` and work by rule. The replay digest binds the
geometry and poses to the trace. The offline builder rejects missing evidence.

## Reference run

| Pilot | Walk | Sprint | Squat | Whole sequence | Verified intervals | Unresolved |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 01 | ≥12.000 mm | ≥12.000 mm | ≥8.629 mm | ≥8.629 mm | 374 | 0 |
| 02 | ≥9.475 mm | ≥10.596 mm | ≥7.888 mm | ≥7.888 mm | 361 | 0 |

Two native release runs on Linux x86-64 produced identical
`gait-trace.json` and `gait-replay.json` bytes. The first pilot had 408,596
candidates and 419,048 narrow queries in accepted intervals. The second
had 571,295 candidates and 623,791 queries. The `gait-metrics.json` file records
host details and timing, including any retries, separately from decisions.

The 45 Hz cadence describes the commanded motion. These are offline checks.
The [native/WASM restart controls](../../docs/non-penetration-replay.md)
exercise separate guarded inputs.
