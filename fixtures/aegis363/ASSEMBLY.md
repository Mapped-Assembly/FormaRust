# Aegis 11 · partial assembly

[Issue #363](https://github.com/Mapped-Assembly/FormaRust/issues/363) asks whether
an exposed half of a unit still protects the pilot, and whether a blocked
panel can finish installation safely. These are separate trials. The first
moves both pilots in three fits. The second moves actual chest plates on a
standing pilot, with the carrier and stop controlled by the Rust scene.

## Reproduce

Use stable Rust and Python 3.10+ from the repository root. The Rust core
workflow runs the ordinary debug controls and names all three expensive
release tests explicitly. Download its `aegis363` artifact or run locally.

```sh
export AEGIS363_GAIT_OUT="$PWD/target/aegis363"
cargo test --locked -p forma-core --test aegis363
cargo test --release --locked -p forma-core --test aegis363 -- --exact \
  gait::corrected_both_pilots gait::assembly::partial_gaits \
  gait::assembly::chest_installation --nocapture --test-threads=1
python3 scripts/aegis363/gait.py "$AEGIS363_GAIT_OUT" "$AEGIS363_GAIT_OUT/gait.html" --partial
python3 scripts/aegis363/assembly.py "$AEGIS363_GAIT_OUT" "$AEGIS363_GAIT_OUT/assembly.html"
```

Open both files offline. In the gait viewer, pause on a pose and switch
between **Front only**, **Rear only** and **Locked**. In the installation
viewer, choose which plate starts on the mount. Select **Blocked** and
**Detail** to inspect the obstacle. Compare **Resume**, **Seated** and
**Locked** to see the difference between reaching a pose, transferring
support and receiving a lock. The ring marks a vertex attached to the
carrier. The handoff replay interpolates verified linear moves at an
illustrative speed. Both viewers read native results.

## Installed surfaces

[Fit::half](../../crates/forma-core/tests/aegis363/gait/fit.rs) clips each
of the 17 units in the original child frame, before tailoring, binding or
posing. A face in the split plane belongs to the front. A regression walks
each source triangle and accounts for both sets of fragments. The corrected
chest and collar retain their cuts at lock. The other units return to the
single uncut surface. No decal, duplicate locked layer or masking operation
contributes to a proof.

Both pilots follow the [same 325 commands](GAIT.md) per configuration. The
initial pose, complete 45 Hz motion and 21 protected pairs use the same
two continuous verifiers. Each half keeps all 9,892 arm-influenced skin
triangles. Values are conservative material gap bounds, rounded down,
for the entire walk, sprint, stop and squat sequence. Refinement can stop
above 12 mm. The threshold is 2 mm.

| Pilot | Fit | Armor triangles | Intervals | Lower bound |
| --- | --- | ---: | ---: | ---: |
| 01 | Front | 12,564 | 336 | 8.525 mm |
| 01 | Rear | 9,992 | 336 | 12.000 mm |
| 01 | Locked | 18,036 | 336 | 8.510 mm |
| 02 | Front | 12,576 | 349 | 7.269 mm |
| 02 | Rear | 10,020 | 349 | 6.939 mm |
| 02 | Locked | 18,036 | 349 | 6.486 mm |

The installed-fit claim covers the arms and arm-influenced skin against
spine, chest and collar. Adjacent torso pieces can intersect in the source
fit, including chest against collar. The checks do not establish clearance
between all neighbors or an installation route for all 34 halves.

## Block and recover the second plate

[The installation test](../../crates/forma-core/tests/aegis363/gait/assembly/mod.rs)
runs both orders for each pilot. One plate is already mounted. The second
starts 480 mm from its seat as a child of the carrier frame. A rigid parent
constraint defines support. The trial measures neither grip forces nor
latch strength. The spine and collar are fitted later in this order and are
absent from the approach scene.

1. Check both starting plates, the stop and the pilot. Check the approaching
   plate and the moving stop against the seated half, 14 other installed
   units, all arm skin and 3,316 additional torso liner triangles. The armor
   and 80 × 64 × 20 mm stop have 1 mm shell thickness. Skin has zero radius.
2. Advance to 340 mm from the target, then request the entire remaining
   stroke. Both endpoints clear the stop. Place the stop center 200 mm outward
   from the plate's leading seated vertex, aligned in X and Y. First clearance
   occurs with 213 mm remaining, including 10 mm half-depth, 1 mm combined
   radii and 2 mm free space. The analytic limiting fraction is 127/340.
3. Require the [M3 guard](../../docs/non-penetration-runtime.md) to bracket
   that fraction within 1e-5, report the real panel and stop triangles and
   recheck the shortened motion. Preview and execution agree. The accepted
   pose is 213.000640869 mm short of the mount. The rejected witness is
   deliberately on the unsafe side of the bracket.
4. Retry against the same obstruction. The scene, carrier support, panel
   identity, revision and completion receipt must stay unchanged. A stale
   command, stale surface, exhausted query budget, early seat or premature
   lock also fails. A failed auxiliary sweep discards the staged scene.
5. Withdraw the stop 800 mm upward and 25 mm toward the pilot while holding
   the carrier. Resubmit the original mount destination. Only at that exact
   pose can the same ID transfer to the mount without changing its position.
   Both seats are required. Replace the two halves with one checked 2,128-face
   chest and keep both serials in one receipt. Detaching the first plate,
   substituting the wrong panel or repeating the lock cannot earn credit.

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
