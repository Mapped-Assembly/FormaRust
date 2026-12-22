# Oblique and multi-axis Boolean operations

In the standalone workbench, select **37° port**. The barrel has a 32 mm
outside diameter, a 20 mm bore and an 80 mm length. A 12 mm drill passes
through both walls. Select the drill sketch to edit its radius. Rebuild
and select **Cross-drilled port** to inspect the result. Change **Preview
steps** from 8 to 32 and export each version. Both files should be identical.
Enable **Exact only** on the same operation to test rollback. Its unequal
cylinders require non-conic intersection curves.

Select **3-axis block** to drill a 60 × 44 × 40 mm billet with 6 mm
corner radii. Three bores of radii 10, 8 and 6 mm meet at the center
along Z, X and Y respectively. Select **Y bore radius**, change 6 to 7 mm
and apply. The integrated volume drops from 80,578.900 to 79,507.783 mm³.
**Undo** restores the original STEP bytes. The bore intersections use
bounded trims. For an exact three-way example, see the equal cylinders
in the [multi-axis fixtures](../fixtures/boolean176/multiaxis.json).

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

## Common sweep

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

## Independent face coordinates

When a common sweep cannot accommodate every support, Rust processes
each face in its own coordinates. This covers three independent drill
directions and stock with a plane parallel to a sweep section.

1. Parameterize a plane by parallel lines or a cylinder by two half-angle
   charts. Intersect each line with the other supports. The heights are
   roots of linear or quadratic equations.
2. Split at tangencies and changes of ordering. Discriminants locate
   repeated roots and pairwise resultants locate shared heights. Coalesce
   repeated events before classifying the material on each side of a patch
   with the original Boolean expression.
3. Give both incident faces a common coordinate along each trim. Split at
   vertices from either side, sew opposite edge uses and integrate the
   oriented surface flux to get the enclosed volume.
4. Sample each shared trim consistently for the preview. Split internal
   seams at intermediate vertices so adjacent triangles meet. STEP and
   volume are independent of preview sampling.

## Scope

The section kernel handles parallel sweeps and compatible transverse
cuts first. The two spatial paths accept finite cylinders, planar stock,
layers and holes. Mixed line and circular-arc contours are supported
when replacing each arc with its chord yields a convex polygon. Rust
toggles membership in the circular segment between each chord and arc
to recover the contour. Full circles are handled directly.

Spatial limits include 128 profile edges per converted operand, 32
supports per expression and 1,800 strips or patches. The common sweep
allows 256 stations and the face path allows 512 events per chart.
Workbench mesh limits also apply. Near-tangencies, slivers and ambiguous
stitches can still cause rejection. Nonconvex chord polygons outside
the section kernel and general spline surface intersections remain
unsupported. A spline used to trim an analytic surface does not provide
a general freeform surface solver. Keep the editable JSON for reopening
these models. General STEP reimport is tracked separately in #179.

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
For three mutually perpendicular cylinders of equal radius centered at
the crossing, the common volume is `8(2 − √2)r³`. Inclusion-exclusion
gives the union. Other cases use elementary volumes or independent solid
constructions. The suite compares 61 designs in native Rust and offline
Chromium. It also reopens three browser exports from the example buttons,
including the edited block.
The comparator checks raw STEP edge incidence before reading, validates
the reopened topology, counts solids and integrates each signed volume.
The standalone HTML, exports and renders stay outside the repository.
