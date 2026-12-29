# Aegis 11 · corrected locked suit

This is the **corrected fit** row of [#363](https://github.com/Mapped-Assembly/FormaRust/issues/363).
The [original](README.md) still fails at rest and at its saved crossing phases.
Both pilots now pass those same poses and the entire prescribed motion with a
second cut of the armor. The pilot geometry and motion commands are unchanged.
See [partial assembly](ASSEMBLY.md) for the cut halves and support handoff.

## Reproduce

Use stable Rust and Python 3.10 or newer from the workspace root. The full run
uses the release profile because it checks over 35 billion possible face pairs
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
and all 17,528 source armor triangles. It cuts the chest and collar at their
existing physical split planes and checks the partition area of each source
face. Both plates stay rigidly attached to their original bone after lock.
Each fragment appears once. This gives 18,036 triangles per pilot in 17 units.
The replay and the verifier use the same cut. No extra original plate or
collision-only proxy is installed.

All offsets below are physical millimetres. Let d be signed distance along
local +Z from the child split plane, positive toward the front. Y stays fixed.

| Region | Pilot 01 | Pilot 02 |
| --- | --- | --- |
| Chest front X factor | 0.60 | 0.52 |
| Chest rear X factor | 0.90 | 0.72 |
| Spine X factor | 1.00 | 0.85 |
| Shoulder radius about the bind upper arm | 0.80 | 0.80 |
| Forearms, gloves and all other units except collar | Original | Original |

For both pilots, front and rear chest Z become 195 + 0.35d and −145 + 0.35d.
The collar keeps its width with Z = 112 − 0.25Y + 0.4d in front and
−100 + 0.60Y + 0.4d behind. The open sides leave room for the shoulders.
The upper arm keeps its axial reach. This is an articulated geometry fixture,
without a structural analysis of the plates or their attachments.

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
The free material gap must exceed **2 mm**. Armor has 0.5 mm radius on each
side and skin has zero radius. There are no permitted contacts in these 21
pairs. Other pairings, the display liner, partial installation, dynamic loads
and unrestricted user motion are outside this result.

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
gap bounds in `gap_order` and work by rule. The replay digest binds the
geometry and poses to the trace. The offline builder rejects missing evidence.

## Reference run

| Pilot | Walk | Sprint | Squat | Whole sequence | Verified intervals | Unresolved |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 01 | ≥12.000 mm | ≥12.000 mm | ≥8.510 mm | ≥8.510 mm | 336 | 0 |
| 02 | ≥6.486 mm | ≥6.939 mm | ≥7.716 mm | ≥6.486 mm | 349 | 0 |

Three native release runs on Linux x86-64 (AMD EPYC 9V74) produced identical
`gait-trace.json` and `gait-replay.json` bytes. Timing varies with host load.
The first run reported a 77,028 KiB peak resident set for the test process
including evidence preparation. Counters below cover accepted M2 intervals.
Times include mesh generation, both verifiers and any retries per command.
`gait-metrics.json` records host details and timing separately from decisions.

| Pilot | Candidates | Narrow queries | p95 | Worst |
| --- | ---: | ---: | ---: | ---: |
| 01 | 602,920 | 629,398 | 64.42 ms | 443.22 ms |
| 02 | 743,516 | 832,316 | 40.10 ms | 1,024.08 ms |

The 45 Hz cadence describes the commanded motion. These measurements are
offline verification costs. The [native/WASM restart controls](../../docs/non-penetration-replay.md)
exercise separate guarded inputs.
