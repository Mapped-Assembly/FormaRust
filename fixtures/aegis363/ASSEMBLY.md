# Aegis 11 · installing the full suit

[Issue #363](https://github.com/Mapped-Assembly/FormaRust/issues/363) requires
a blocked panel to remain supported, unable to seat or earn a lock until
the obstruction clears. This fixture exercises **every one of the 34 halves**
on each pilot in front-first and rear-first order. Each of the four runs
starts with no armor installed. Each ends with 17 locked units.

## Reproduce

Use stable Rust, Node.js 20+ and Python 3.10+ from the repository root. The Rust core
workflow runs the ordinary debug controls and names all three expensive
release tests explicitly. Download its `aegis363` artifact or run locally.

```sh
export AEGIS363_GAIT_OUT="$PWD/target/aegis363"
cargo test --locked -p forma-core --test aegis363
cargo test --release --locked -p forma-core --test aegis363 -- --exact \
  gait::corrected_both_pilots gait::assembly::partial_gaits \
  gait::assembly::full_suit_installation --nocapture --test-threads=1
python3 scripts/aegis363/gait.py "$AEGIS363_GAIT_OUT" "$AEGIS363_GAIT_OUT/gait.html" --partial
node scripts/aegis363/check-coverage.mjs
python3 scripts/aegis363/assembly.py "$AEGIS363_GAIT_OUT" "$AEGIS363_GAIT_OUT/assembly.html"
```

Open both files offline. In the gait viewer, pause on a pose and switch
between **Front only**, **Rear only** and **Locked**. In the installation
viewer, choose a pilot and which side installs first. Pick any unit and
either panel, then use **Blocked** and **Detail** to inspect the stop.
Compare **Resume**, **Seated** and **Locked** to see the difference between
reaching a pose, transferring support and receiving a lock. The ring marks
a vertex attached to the carrier. **Full suit** jumps to the last lock.
The replay interpolates verified linear moves at an illustrative speed.
Both viewers read native results.

## Installed surfaces

[Fit::half](../../crates/forma-core/tests/aegis363/gait/fit.rs) clips each
of the 17 units in the original child frame, before tailoring, binding or
posing. A face in the split plane belongs to the front. A regression walks
each source triangle and accounts for both sets of fragments. All 17 units
retain the cuts at lock. Sixteen rigid side guards travel with the
front halves. The [new extensions](GAIT.md#extended-rigid-plates) are
part of 15 front and four rear halves throughout staging, obstruction,
withdrawal and seating. The mounted streams must equal the ordered front
and rear triangles of the gait mesh exactly. Even a replacement with the
right triangle count and different face order fails.

Both pilots follow the [same 325 commands](GAIT.md) per configuration. The
initial pose and each interval of the 45 Hz sequence require two independent
clearance proofs for all 153 pairs. Each configuration retains all 26,756
skin triangles with the [flexible layer](GAIT.md#protective-coverage).
The table gives conservative material clearance bounds for
the entire sequence, rounded down. The threshold is 2 mm. Each run refines
its own intervals, so a partial fit can have a looser lower bound than the
locked suit.

| Pilot | Fit | Armor triangles | Intervals | Lower bound |
| --- | --- | ---: | ---: | ---: |
| 01 | Front | 12,864 | 505 | 2.457 mm |
| 01 | Rear | 10,012 | 436 | 2.939 mm |
| 01 | Locked | 22,876 | 547 | 2.457 mm |
| 02 | Front | 12,876 | 473 | 2.355 mm |
| 02 | Rear | 10,040 | 412 | 3.683 mm |
| 02 | Locked | 22,916 | 506 | 2.355 mm |

Each interval accounts for all 136 combinations of two different armor
units and the 17 comparisons against the full covered skin. The six runs cover
1,950 commands, including the transitions between gaits. Together they
produce 2,879 verified intervals and 440,487 pair bounds. The lowest
partial bound is between Pilot 02's front −X boot panel and the
flexible layer in sprint.

## Install all 34 halves and recover from obstruction

The [standing cell](../../crates/forma-core/tests/aegis363/gait/assembly/kit.rs)
starts with the flexible layer over all 26,756 skin triangles and 34 panels on kinematic
carriers. The panels start 850 mm from their own mounts along world +Z
(front) or −Z (rear). The [installation test](../../crates/forma-core/tests/aegis363/gait/assembly/mod.rs)
runs a separate cell for each pilot and order. Within a cell, serials,
positions, locks, support and the stop persist from stroke to stroke.

Install boots, shins, thighs, pelvis, gloves, forearms, shoulders, helmet,
collar, spine, then chest. Bilateral units go +X then −X. The chest back
passes outside the shoulders and collar, so it goes last. Front-first
means the front half goes first for each pair, and rear-first reverses
that choice. A first seat alone never earns a lock.

1. Before motion, verify all staged panels against the skin, each other and
   the stop. For each subsequent stroke, check both the panel and the stop
   against all waiting and seated halves, locked units and the entire skin.
   The armor and 80 × 64 × 20 mm stop have 1 mm shell thickness. The two moving
   objects must also clear the full 4.5 mm offset of the skin. A regression
   places each object 4 mm from bare skin and requires rejection with
   the layer present. No contact exemptions apply.
2. Bring the active half to 480 mm from its mount. Move the stop overhead at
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

### Reference run

| Pilot | First side | Recovered panels | Locks | Lowest bound against the layer or other armor |
| --- | --- | ---: | ---: | ---: |
| 01 | Front | 34/34 | 17 | 3.057 mm |
| 01 | Rear | 34/34 | 17 | 3.057 mm |
| 02 | Front | 34/34 | 17 | 2.804 mm |
| 02 | Rear | 34/34 | 17 | 2.804 mm |

The table summarizes accepted motion including withdrawal. The panel–stop
limit above is separate. The lowest other bound occurs on both pilots
as the second −X glove panel approaches its seated mate. Each run has 289
recorded poses and ends at revision 256. A blocked retry leaves the clock unchanged.

The [cell guard](../../crates/forma-core/tests/aegis363/gait/assembly/guard.rs)
uses the swept bounds of both endpoints for rigid translation. A separating
axis must prove more than 2 mm after radii and rounding. The trace still
accounts for these pairs with zero narrow queries. Inconclusive bounds
require the shared shell sweep and the independent interval checker.
The shared checker divides long translations into spans up to 160 mm for
nearby pairs. No intermediate proof commits a state. The independent
checker covers the full original interval. A negative control moves the
stop through the skin between clear endpoints.

The carriers and mounts are rigid constraints. The trial does not model
gripper bodies, latch loads, garment mechanics, other installation
orders or a moving pilot during installation. Both installation and gait verification
check every unit against every other unit and the entire covered pilot.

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
