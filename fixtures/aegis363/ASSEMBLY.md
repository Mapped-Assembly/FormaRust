# Aegis 11 · partial assembly

[Issue #363](https://github.com/Mapped-Assembly/FormaRust/issues/363) asks whether
an exposed half of a unit still protects the pilot, and whether a blocked
panel can finish installation safely. These are separate trials. The first
moves both pilots in three fits. The second installs six torso panels on a
standing pilot. The Rust scene controls the active carrier and stop.

## Reproduce

Use stable Rust and Python 3.10+ from the repository root. The Rust core
workflow runs the ordinary debug controls and names all three expensive
release tests explicitly. Download its `aegis363` artifact or run locally.

```sh
export AEGIS363_GAIT_OUT="$PWD/target/aegis363"
cargo test --locked -p forma-core --test aegis363
cargo test --release --locked -p forma-core --test aegis363 -- --exact \
  gait::corrected_both_pilots gait::assembly::partial_gaits \
  gait::assembly::torso_installation --nocapture --test-threads=1
python3 scripts/aegis363/gait.py "$AEGIS363_GAIT_OUT" "$AEGIS363_GAIT_OUT/gait.html" --partial
python3 scripts/aegis363/assembly.py "$AEGIS363_GAIT_OUT" "$AEGIS363_GAIT_OUT/assembly.html"
```

Open both files offline. In the gait viewer, pause on a pose and switch
between **Front only**, **Rear only** and **Locked**. In the installation
viewer, choose a pilot and which side installs first. Pick a unit and its
second panel, then use **Blocked** and **Detail** to inspect the stop.
Compare **Resume**, **Seated** and **Locked** to see the difference between
reaching a pose, transferring support and receiving a lock. The ring marks
a vertex attached to the carrier. The replay interpolates verified linear
moves at an illustrative speed. Both viewers read native results.

## Installed surfaces

[Fit::half](../../crates/forma-core/tests/aegis363/gait/fit.rs) clips each
of the 17 units in the original child frame, before tailoring, binding or
posing. A face in the split plane belongs to the front. A regression walks
each source triangle and accounts for both sets of fragments. The corrected
spine, chest and collar retain their cuts at lock. The other units return to the
single uncut surface. No decal, duplicate locked layer or masking operation
contributes to a proof.

Both pilots follow the [same 325 commands](GAIT.md) per configuration. The
initial pose, complete 45 Hz motion and 39 protected pairs use the same
two continuous verifiers. Each half keeps all 9,892 arm-influenced skin
triangles and all 3,316 torso liner triangles. Values are conservative material gap bounds, rounded down,
for the entire walk, sprint, stop and squat sequence. Refinement can stop
above 12 mm. The threshold is 2 mm.

| Pilot | Fit | Armor triangles | Intervals | Lower bound |
| --- | --- | ---: | ---: | ---: |
| 01 | Front | 12,564 | 374 | 7.479 mm |
| 01 | Rear | 9,992 | 374 | 10.987 mm |
| 01 | Locked | 18,180 | 374 | 7.479 mm |
| 02 | Front | 12,576 | 361 | 4.899 mm |
| 02 | Rear | 10,020 | 361 | 11.800 mm |
| 02 | Locked | 18,180 | 361 | 4.899 mm |

The original 21 rules protect the arm units and arm skin against the spine,
chest and collar. An additional 18 rules protect the three torso units
against each other, the pelvis, helmet, thighs and liner. Across the six
runs, 1,950 commands produced 2,205 verified intervals. All passed. These
checks do not cover every possible pair of armor units.

## Install the torso and recover from obstruction

[The installation test](../../crates/forma-core/tests/aegis363/gait/assembly/mod.rs)
runs both front-first and rear-first for each pilot. The order is collar,
spine, then chest. Each run starts with all six physical panels staged and
the other 14 units installed. Each panel approaches along world Z. The
[mounts](GAIT.md) stay fixed and the suit and stop retain their positions
between strokes. The clock advances only for accepted moves and handoffs.

1. Verify the staged panels at 650, 970 and 1,290 mm from their mounts,
   on opposite sides of the pilot. Check the moving panel and stop against
   every other panel, previously locked unit, remaining armor, arm skin and
   liner. The armor and 80 × 64 × 20 mm stop use 1 mm thick shells. Skin has
   zero radius. The first panel of each pair seats without obstruction.
2. Bring its mate to 480 mm from the mount. Move the stop overhead at
   Y = 2,100 mm and lower it 350 mm outward from the leading seated vertex,
   aligned in X and Y. Both endpoints of the remaining stroke are clear.
   The first limit occurs with 363 mm remaining, including 10 mm half-depth,
   1 mm combined radii and 2 mm free space. The limiting fraction is 117/480.
3. Require the [M3 guard](../../docs/non-penetration-runtime.md) to bracket
   that fraction within 1e-5, report the panel and stop triangles and recheck
   the shortened motion. Preview and execution agree. Each panel stops
   363.0029296875 mm short of the mount with at least 2.0029 mm free space.
4. Retry against the obstruction. The scene, carrier support, panel
   identity and revision must stay unchanged. A stale command, stale
   surface, exhausted query budget, early seat or premature lock also
   fails. A failed auxiliary sweep discards the staged scene.
5. Lift the stop back overhead while shifting it 25 mm toward the pilot.
   Keep the carrier stationary until clearance is restored. Only at zero
   offset can the same serial transfer to the mount without moving. Require
   both seats before replacing their fragments with one checked canonical
   mesh and a single receipt bearing both serials. Detaching the first
   panel, substituting a serial or repeating the lock fails.

All 24 panels seated across four runs. All 12 obstructed approaches
recovered and locked. Each run ends with exactly one collar (1,028 faces),
spine (368) and chest (2,128). This is a kinematic test of rigid support.
It does not measure grip or latch strength, install the remaining 28 halves,
or certify other unit orders. Raising the front spine plate for squat
clearance reduces abdominal coverage at rest.

The [cell guard](../../crates/forma-core/tests/aegis363/gait/assembly/guard.rs)
divides long translations into proof intervals up to 160 mm to keep each
swept hierarchy within its normal work limits. Intermediate checks cannot
commit state. A second verifier independently bounds the entire linear path.
A control catches a moving stop crossing the pilot between clear endpoints.

## Inspect the evidence

- `partial-trace.json` and `gait-trace.json` contain the interval bounds
  and per-pair work. The four partial mesh digests pin the exact cuts used
  in the gait replay. The timing and work totals are in `partial-metrics.json`.
- `assembly-trace.json` records the held retry, bracket and limiting witness,
  accepted revisions, support changes, per-pair bounds and lock receipt. It
  pins `assembly-replay.json` so a stale recording fails packaging.
- The software renderer uses indexed vertices without reducing precision.
  No browser, private HTML or external physics engine is required to run
  the native acceptance checks.
