# Oblique Boolean operations

In the standalone workbench, select **37° port**. The barrel has a 32 mm
outside diameter, a 20 mm bore and an 80 mm length. A 12 mm drill passes
through both walls. Select the drill sketch to edit its radius. Rebuild
and select **Cross-drilled port** to inspect the result. Change **Preview
steps** from 8 to 32 and export each version. Both files should be identical.
Enable **Exact only** on the same operation to test rollback. Its unequal
cylinders require non-conic intersection curves.

## Interpreting a result

A Boolean node takes earlier solid IDs as `left` and `right`, a `mode` of
`union`, `intersect` or `cut`, and an `exact` flag. New UI operations
default to exact. Optional `preview_steps` ranges from 4 to 64 for spatial
cuts. It affects the display after placement and solving. The physics mesh
continues to use the canonical resolution.

| Quality | Geometry written to STEP |
| --- | --- |
| Exact | Planes and cylinders with lines, circles or ellipses as shared trims |
| Bounded | Same supporting surfaces with adaptive cubic B-spline intersection edges, targeting 0.000001 mm absolute curve error |
| Faceted | Planar mesh faces from the legacy clipping path, only when permitted |

The spatial path reports a numeric integral of the underlying unapproximated
boundary in `boolean_result.volume_mm3`. The separate `volume` field remains
the canonical mesh volume. A positive result reports its solid count and
whether the operands are disjoint or the operation split a solid. Zero-volume
intersections and complete removal return an empty-result error. Degenerate
or ambiguously stitched boundaries fail before commit. Tangencies may be
rejected. Exact refers to the representation of surfaces and trims. Computation
uses double precision and a nominal 0.0000001 mm positional tolerance.

## How the kernel works

1. Recover analytic half-spaces from the operands or reuse the preceding
   spatial Boolean expression. Carry the source feature ID and local
   support index through classification into the report and STEP face names.
   Split faces can share a support. Local indices can change after topology edits.
2. Sweep a section perpendicular to the cylinder axes. Each boundary becomes
   a moving line. Isolate changes in ordering at tangencies, coincident
   parallels and triple intersections. Remove candidate roots introduced
   by squaring and classify material on both sides of each interval.
3. Represent shared endpoints as affine functions plus circular radicals.
   A single radical maps to a conic. For two distinct radicals, bound
   each cubic span using the Bernstein coefficients of the squared residual.
   Subdivide until it fits the curve budget or reject. This floating-point
   check is specific to the trim, with no implied manufacturing tolerance.
4. Stitch the oriented faces, split station edges at intermediate vertices,
   and require two opposite uses of every edge. Integrate oriented section
   areas with composite Simpson quadrature after a cosine substitution.
   Group shells by connectivity and assign negative shells to the smallest
   enclosing positive shell. Keep tessellation out of STEP serialization.

## Scope

Two finite cylinders can have different lengths, radii, offsets and 3D
orientations. Cylindrical axes in a longer expression must all be perpendicular
to one common sweep direction. The plane supports must intersect the sweep
planes transversely. Solid profiles in this path are full circular loops or
convex polygons, including supported holes and layers. The existing section
kernel handles parallel sweeps and compatible transverse cuts first.

Unsupported combinations include non-coplanar sets of three independent
axis directions, mixed arc and line profiles outside the section kernel,
and general spline intersections. Budgets include 32 supports, 256 stations,
1,800 strips and the workbench mesh limits. Conditioning near tangencies and
very small features can cause rejection. Keep the editable JSON. General
STEP reimport is tracked separately in #179.

## Reproduction

Run from the repository root. Build with the project's Rust toolchain,
wasm-bindgen and Studio dependencies. Use a clean Python environment with
Playwright and Chromium for the first stage. Optionally set `CHROMIUM` to
the browser executable. The runner checks that the CAD comparison packages
are absent, drives the real file controls offline and records failures.

```sh
cargo test --workspace --locked
cargo build --locked -p forma-core --example boolean_check
bash scripts/build-browser.sh
FORMA_WORKBENCH=1 node bindings/studio/build.mjs target/Boolean-Lab.html
python scripts/verify-booleans.py target/Boolean-Lab.html target/debug/examples/boolean_check target/boolean176
```

Use a separate environment with `cadquery-ocp` for the second stage.

```sh
python scripts/check-boolean-step.py target/boolean176
```

[Limits](../fixtures/boolean176/limits.json) are fixed before comparison.
The [results](../evidence/studio/boolean176.json) give volumes in mm³.
For long equal-radius cylinders centered at the crossing, a section has
area `4(r² − y²) / sin(θ)`. Its integral is `16r³ / (3 sin(θ))`.
Other cases use elementary volumes or independent solid constructions.
The comparator checks raw STEP edge incidence before reading, validates
the reopened topology, counts solids and integrates each signed volume.
The standalone HTML, exports and renders stay outside the repository.
