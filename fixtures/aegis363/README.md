# Aegis 11 · Acceptance 01

[FormaRust #363](https://github.com/Mapped-Assembly/FormaRust/issues/363) starts
with a negative regression. A passing test means the checker found the original
interference. Both pilots fail at rest. Each later sample starts from the bind
data and remains diagnostic. No pose is committed. The [corrected locked fit](GAIT.md) uses these same
inputs for a separate two-pilot continuous gait test and offline replay.
Every interval checks all 136 pairs of armor units and each unit against
the complete skin with its protective layer during walk, sprint, squat and
transitions. The [coverage audit](GAIT.md#protective-coverage) compares the
original plate fit, extended plates and full suit from six directions.
The [full suit regression](ASSEMBLY.md) installs all 34 halves on each
pilot, tests blocked motion and recovery for each panel and checks both
installation orders. The same geometry drives the three gait configurations.

## Run from the repository root

```sh
cargo test --locked -p forma-core --test aegis363 --test trajectory --test non_penetration --test sweep
```

The [M1 static fit tests](../../docs/non-penetration.md) run the frozen geometry
through the shared Rust scene validator. The [M2 sweep tests](../../docs/non-penetration-sweeps.md)
check the continuous rotating-box control and an imposed motion of the
original crossing faces. The **Rust core** workflow runs all four targets
in a named step on pushes and pull requests before the full workspace suite. Download the `aegis363`
artifact within seven days to inspect `index.html` and `trace.json`.
The tests run without the original HTML, a browser, a GPU or a physics engine.
To build the same trace and viewer locally, use Python 3.10+.

```sh
AEGIS363_OUT="$PWD/target/aegis363" cargo test --locked -p forma-core --test aegis363 -- --nocapture
python3 scripts/aegis363/build.py target/aegis363 target/aegis363/index.html
```

Open `target/aegis363/index.html` locally. Choose **Pair** to remove occluders
or **Triangles** to examine the two faces. Drag to rotate, scroll to zoom.
The overview draws the installed armor, with an overlay at the measured point.
The separate skin test uses the unmasked body. **Continuous control** shows the
box sweep. **First limit** jumps to the boundary. **Save trace** exports the same
measurements as `target/aegis363/trace.json`. The displayed meshes are rounded
to float32 after evaluation. The Rust tests run in float64.

## Frozen observations

The two triples in each trace pair give the unit, child stream and triangle,
all zero-based. The table uses child 0. Slot 17 denotes skin and uses the
original index buffer. Edge fractions are local segment parameters.
They do not measure elapsed time.

| Pilot | Input | Edge mesh / face | Obstacle / face | Edge | Fraction |
| --- | --- | --- | --- | --- | ---: |
| 01 | Stand 0.08 | Shoulder 14 / 111 | Chest 2 / 44 | 0 → 1 | 0.37460386 |
| 01 | Sprint 0.50 | Forearm 9 / 151 | Chest 2 / 898 | 0 → 1 | 0.44585489 |
| 02 | Walk 0.08 | Forearm 9 / 88 | Spine 1 / 172 | 1 → 2 | 0.82577559 |
| 02 | Sprint 0.50 | Forearm 9 / 30 | Chest 2 / 1031 | 2 → 0 | 0.52804412 |
| 02 | Sprint 0.50 | Hand skin 17 / 4646 | Spine 1 / 125 | 1 → 2 | 0.52704299 |

The first four rows reproduce the issue. The additional hand observation checks
that hiding covered skin cannot erase evidence. The walk obstruction lies on
the **rear spine half**. The upper rear projections belong to the chest mesh.
The fixture has no separate backpack collider.

The reference solve uses original world vertices and a NumPy 3×3 linear solve.
Rust regenerates poses from joints, poses local vertices and independently
intersects open edges with triangle planes using signed subareas. The original
rounded sprint pair must also pass the issue's 1e-6 comparison. Its intersection
in mm is (184.799247, 1258.567514, 321.964752). The surface gap is zero.
This does not give a penetration depth. The proposed free armor gap is 2 mm.
No initial overlap earns an exemption.

Every probe checks both chains (8–10 and 14–16) and all 9,892 triangles with
any arm skin influence against spine 1, chest 2 and collar 3. This includes
mixed transition rings. A broad check only prunes disjoint triangle bounds.
The trace keeps one strict hit per detected pair plus the specific saved
witness. A missing hit is unresolved. A transverse crossing disproves clearance,
while this test cannot certify a clear sample, a solid interior or a swept path.
The checker excludes boundary and near-parallel ambiguities. Separate exact
box controls exercise containment, named touching, forbidden adjacent contact
and a thin plate. The existing trajectory preview must retain
`path_verified: false` and its discrete-sample limitation.

## Source, frames and motion

Aegis-11.html SHA-256 is
`8797dd3845e63c187e7933dc7d97f8808c788764cb8c6149cae88e4681f41448`.
The source credits [MakeHuman](https://github.com/makehumancommunity/makehuman)
and [CC0 assets](https://github.com/Loverci/makehuman-assets). Only geometry,
rig data and numerical references are included here. No textures, private HTML,
Three.js or MuJoCo binaries are redistributed.

- `geometry.zip` stores little-endian arrays in pilot directories 0 and 1.
  Each pilot has 17,528 installed triangles, split into 38 non-decal streams.
  Armor XYZ contains float32 triples in source order. Skin has 14,517 XYZ
  vertices, four uint8 joints and four float32 weights per vertex, plus 26,756
  triangles of uint16 indices. Bind offsets use the original joint origins.
- `rig.json` binds each child to a bone using its column-major local matrix.
  All helmet subparts retain distinct part IDs. The six excluded decal children
  per pilot are listed explicitly. Separate docking adapters, latch hardware,
  hair, clothing and render-only face copies are outside these link pairs.
  In child space the split is the sign of the dot product of `split` with
  (x,y,z,1). Positive is front. The test clips each surface, preserves area,
  and checks witnesses on the cut fragments. Locked probes use the uncut mesh
  once. The halves are open surfaces, with no inferred caps or solid volume.
- `cases.json`, `skin.json` and `checkpoints.json` hold world references,
  including blended skin vertices. `SHA256SUMS` pins all five inputs. The
  loader checks them before scoring. Source scale is 100 mm per scene unit,
  +Y up, +Z forward, root at the origin with identity rotation. Pilot scales
  are 1 and 1.055. Live mode uses a closed visor and applies the original
  0.001 scene-unit base offset.
- `pose.rs` ports the live generator, including leg reach clamps, absolute
  arm directions and wrist rotation. The source commands bound the motion.
  No anatomical or manufacturing limits are inferred. The test checks both
  wrist reach extrema at 45 Hz over two cycles per gait, periods 1.16 s and
  0.74 s, opposite arms half a cycle apart, elbow angles 0.535043075 and
  1.591591746 radians and each squat depth. Tolerances are 1e-8 scene units,
  radians or dimensionless fractions as applicable. These are command targets.
  The saved phases are exact inputs independent of tick alignment.

### Optional provenance check

With the fingerprinted source, NumPy, Playwright and Chromium installed, export
to a new directory. The extractor injects a readout before the first frame in
an offline browser. It saves installed geometry and the pre-mask index buffer.
Compare the uncompressed arrays and numeric references if compression libraries
or floating-point formatting differ between machines.

```sh
python3 scripts/aegis363/extract.py /path/to/Aegis-11.html target/source363 --chromium /path/to/chromium
(cd target/source363 && sha256sum -c ../../fixtures/aegis363/SHA256SUMS)
```

## Continuous counterexample

The box spans [0,300] × [−20,20] × [−15,15] mm. It rotates about world Z
by −30° + 60°u. The plate spans [295,305] × [−200,200] × [−40,40] mm
before shifting by d along X. It covers the full YZ projection. The signed
X gap is therefore `295 + d − 300 cos θ − 20 |sin θ|`. Negative values
measure X overlap. Support increases until the first extremum at
`θ = −atan(20 / 300)`. The minimum occurs twice and equals
`295 + d − hypot(300, 20)`. The exact analytic expression and a separate
bracket using transformed triangle vertices must agree.

| Plate shift | Endpoint gaps | Midpoint gap | Minimum gap | First 2 mm boundary |
| ---: | ---: | ---: | ---: | ---: |
| 0 mm | 25.192379 | −5.000000 | −5.665928 | 0.2203326066435 |
| +7.5 mm | 32.692379 | 2.500000 | 1.834072 | 0.4047054870446 |
| +15 mm | 40.192379 | 10.000000 | 9.334072 | None |

The original safe and violating bounds are approximately 0.2203324916004692
and 0.2203329078145405. The test requires width ≤ 1e-5 and chooses the lower
bound. Only this prescribed sweep has this proof. Corrected suit fits, panel
approach, runtime blocking and recovery, general deformation bounds, continuous
mesh verification and cross-host parity remain outside this first regression.
