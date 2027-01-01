# Aegis 11 · full suit motion

This is the **corrected fit** row of [#363](https://github.com/Mapped-Assembly/FormaRust/issues/363).
The [original](README.md) still fails at rest and at its saved crossing phases.
Both pilots now pass those same poses and the entire prescribed motion with
fixed plate extensions and a flexible protective layer. The pilot geometry
and motion commands are unchanged.
See [partial assembly](ASSEMBLY.md) for the cut halves and support handoff.

## Reproduce

Use stable Rust, Node.js 20+ and Python 3.10+ from the workspace root. The full run
uses the release profile because each locked interval accounts for more than
800 million possible face pairs before pruning. The ordinary debug suite covers the saved poses, error bounds,
frozen arm and between-tick negative controls. Rust core CI runs both.

```sh
cargo test --locked -p forma-core --test aegis363 --test shell_sweep
export AEGIS363_GAIT_OUT="$PWD/target/aegis363"
cargo test --release --locked -p forma-core --test aegis363 -- --exact gait::corrected_both_pilots --nocapture
node scripts/aegis363/check-coverage.mjs
python3 scripts/aegis363/gait.py "$AEGIS363_GAIT_OUT" "$AEGIS363_GAIT_OUT/gait.html"
```

Open `gait.html` offline or download the `aegis363` CI artifact. Select a
pilot and jump to Walk, Sprint or the deepest Squat. The timeline selects
recorded frames. Inspect the pair with the lowest certified bound in a
stage or the complete sequence. The viewer highlights both surfaces at
the last recorded pose at or before that interval. The displayed bound
applies to the whole interval. A software depth buffer renders the installed
plates, flexible layer and complete pilot. Pause and use **Compare sides**
to inspect the changes at the same pose. Switch between **Previous**
(#386), **Extended** and **Extended + flex**. Green marks new faces.
Choose a pose, stage or all poses to compare rigid hit counts. The
viewer reports the native grid measurements. A screen raster can round
grazing edge hits differently. The clearance bounds apply to the complete
configuration, independently of camera or display settings.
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
The 16 side guards in [#386](https://github.com/Mapped-Assembly/FormaRust/pull/386)
added 128 triangles per pilot, giving a baseline of 22,684 and 22,724.
The new extensions add another 172 front and 20 rear triangles per pilot,
for totals of 22,876 and 22,916. The test compares the original triangle
streams in order, checks each new quad for two attachment vertices and
rejects transverse crossings with its own panel.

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

[The installation fit](https://github.com/Mapped-Assembly/FormaRust/pull/384)
passed at rest. Its moving geometry remains a negative control. For each
pilot, the test reproduces five transverse intersections in the original
triangle streams before applying any shell thickness.

| Pose index (from zero) | Stage | Surfaces that crossed |
| ---: | --- | --- |
| 40 | Walk | Pelvis and skin |
| 165 | Sprint | Shoulder and forearm, shoulder and skin |
| 280 | Squat | Pelvis and thigh, thigh and skin |

For the other 14 units, first place the source halves in the standing frame.
The shoulders retain the previous 0.80 radial cut about the upper arm
before this step. Apply the fixed affine cuts in
[limbs.rs](../../crates/forma-core/tests/aegis363/gait/limbs.rs) and
[fit.rs](../../crates/forma-core/tests/aegis363/gait/fit.rs) in millimetres.
The front pelvis guard sits higher and narrower between the flexing thighs.
The rear belt stays below the lumbar plate. Shorter rear thigh and calf
panels leave the knee free to bend. The boots retain their toe slope.
The upper arm and forearm plates leave room at the elbow during sprint.
The gloves move outward to clear the hips. Transform each point back
to its bone once and check the round trip. Installation and all three
gait configurations use these fixed mounts and recalculated radii.

## Protective coverage

[Sixteen rigid side guards](../../crates/forma-core/tests/aegis363/gait/returns.rs)
extend 13 front panels. The spine, chest and helmet gain a guard on
each side. Each shin, boot, shoulder, forearm and glove gains one
outboard guard. Four folded quads start at an outboard edge of the
projected hull. Their vertices are bound to the existing bone and enter
the same installation, sweep and obstruction checks as the original
panel. These guards are part of **Previous** in the viewer.

### Extended rigid plates

All 17 units gain metal. The new faces follow 15 front and four rear
halves. Each half retains the exact #386 triangle stream as its prefix.
The additions are fixed to the same bone, with the radius recalculated
before motion. The two forearms receive extensions on both halves.

| Attachment | Rigid additions | Triangles per pilot |
| --- | --- | ---: |
| [Front of torso and head](../../crates/forma-core/tests/aegis363/gait/plates.rs) | Broader breastplate, collar and crown over the helmet | 20 |
| [Both legs](../../crates/forma-core/tests/aegis363/gait/greaves.rs) | Tapered inner and outer thigh guards, medial shin and boot guards, insteps | 80 |
| [Both arms](../../crates/forma-core/tests/aegis363/gait/bracers.rs) | Shoulder caps, elbow folds and glove caps | 72 |
| [Rear panels](../../crates/forma-core/tests/aegis363/gait/plates.rs) | Pelvic belt, folded lumbar flanks and backs of both forearms | 20 |

The arm strips start on the earlier guards. The legs use two supporting
vertices of the panel's projected hull. The other strips start on a
transverse mesh edge. Pilot 02 has a shorter, narrower rear belt to clear
the passing hand and an outward glove cap to clear the thigh. Every
extension moves with its carrier from the start of installation.

### Flexible layer and measurements

The pilot starts in a [continuous underlayer](../../crates/forma-core/tests/aegis363/gait/coverage.rs).
Let S be the union of the 26,756 posed skin triangles and d the distance
to S in millimetres. Model material on the exterior between d = 2.5 and
d = 4.5. This gives a **2.5 mm skin gap** and **2 mm of material**.
A ray from outside toward any skin point must cross both levels.
Distance to a set can change by at most the distance traveled, so that
crossing traverses at least 2 mm of material. The argument holds at every
instant, including between commands, even if the nearest triangle changes.
The [viewer](../../scripts/aegis363/coverage.js) draws the outside of the
union using offset faces, rounded edges and vertex spheres.

The separate [exposure test](../../crates/forma-core/tests/aegis363/gait/visibility.rs)
uses parallel rays on an 8 mm world grid from the front, back, both sides,
above and below. For each ray hitting skin, compare the nearest skin
depth with metal in [#385](https://github.com/Mapped-Assembly/FormaRust/pull/385),
in #386 and in the extended fit. Ignore the extra coverage from metal thickness.
Count a remaining opening as backed only when the ray brackets the two
distance levels. The test rejects the loss of any previously covered ray and
requires zero unbacked rays. The #386 guards still have to improve on
#385 by at least 5 percentage points per pose and 10 on each side.
The new plates must add coverage in every view of every pose, with
at least another 5 points per pose across the six views. The offline
builder requires each pilot to gain 12 points over #386 and reach at
least 50% rigid coverage over the sequence. These are regression
thresholds chosen for this fit. Percentages weight each
skin hit equally across the 326 recorded poses per pilot. They measure
projected coverage and depend on the chosen directions and spacing.

This is a geometric model. Air spaces between individual rigid plates
remain for movement. The layer can bridge close folds and does not model
fabric stretch, seams, ventilation, visor optics, fasteners, impact
resistance or a protective rating.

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
[Generate all 153 unordered pairs](../../crates/forma-core/tests/aegis363/gait/neighbors.rs)
from units 0–16 and the covered pilot at 17. Each of the 136 armor
pairs and 17 armor–layer pairs must have **more than 2 mm** of free
space. Both checks charge 0.5 mm on each side of the armor and the
full 4.5 mm dilation of the complete unmasked skin, including mixed
joint weights. This bounds separation even from the filled envelope
containing the air gap. Each armor–layer bound also proves a lower
bound 4.5 mm larger against the original skin. No pair has a contact
exemption. A locked unit includes both halves. Its internal seam and
self-intersections within the skin are outside this pair policy.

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
without gaps. Workers verify separate command ranges. The test joins
the results in time order and checks continuity before recording them.
The `aegis363.gait.v4` trace stores 18 chord errors, 153 material gap
bounds in `gap_order`, 17 underlying skin bounds in `skin_gap_lower_mm`
and the work for each named pair in every interval. The `exposure` entries
follow the recorded pose order. Each view stores rigid hit counts for
#385 (`initial_rigid`), #386 (`before_rigid`) and the extended plates
(`after_rigid`). The two extension counts in the replay identify the
trailing faces of the front and rear halves independently.
The offline builder checks the expected triangle products and binds the
replay geometry and poses to the trace by digest.

## Reference run

Rigid coverage rose from **40.22% to 52.78%** across both pilots.
The extended plates intercepted 10,708,958 of 20,290,142 sampled rays
to skin, up from 8,161,007. The flexible layer backed all remaining
9,581,184 rays. The gain across the six views was at least 5.81
percentage points at every pose. All 3,912 individual projections
gained rigid coverage.

| Pilot | Rays to skin | #386 rigid | Extended rigid | Flex only | Uncovered |
| --- | ---: | ---: | ---: | ---: | ---: |
| 01 | 10,925,110 | 41.538% | 54.521% | 45.479% | 0 |
| 02 | 9,365,032 | 38.686% | 50.747% | 49.253% | 0 |

The motion rows use samples tagged with that stage. The overall figures
also include standing, transitions and holds.

| Pilot | Motion | #386 rigid | Extended rigid |
| --- | --- | ---: | ---: |
| 01 | Walk | 39.82% | 54.44% |
| 01 | Sprint | 41.10% | 54.56% |
| 01 | Squat | 44.96% | 54.79% |
| 02 | Walk | 36.68% | 50.23% |
| 02 | Sprint | 38.76% | 51.15% |
| 02 | Squat | 42.15% | 51.32% |

The following bounds cover armor against other units and the outer
surface of the flexible layer. Its inner surface stays 2.5 mm from skin.
The separate armor-to-skin bounds are at least 7.698 mm and 6.855 mm.

| Pilot | Walk | Sprint | Squat | Whole sequence | Verified intervals | Unresolved |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 01 | ≥3.198 mm | ≥3.235 mm | ≥2.457 mm | ≥2.457 mm | 547 | 0 |
| 02 | ≥3.188 mm | ≥2.355 mm | ≥2.393 mm | ≥2.355 mm | 506 | 0 |

Pilot 01 is limited by the spine and +X thigh just before maximum squat
depth (6.1778–6.2000 s). Pilot 02 is limited by the −X boot and flexible
layer in sprint (3.4978–3.5089 s). The exact closest distances may be larger.

Two native release runs on Linux x86-64 produced identical
`gait-trace.json` and `gait-replay.json` bytes. Pilot 01 had 25,983,991
candidates and 33,954,613 narrow queries in accepted intervals. Pilot 02
had 20,487,060 candidates and 26,670,732 queries. The `gait-metrics.json`
file records host details and timing, including retries, separately from
decisions.

The 45 Hz cadence describes the commanded motion. These are offline checks.
The [native/WASM restart controls](../../docs/non-penetration-replay.md)
exercise separate guarded inputs.
