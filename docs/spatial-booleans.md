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

Select **Clevis** to try a concave profile. The round-ended slot separates
two 20 mm arms. A pin drill of radius 4 mm crosses the arms at 82° to Z.
Select **Pin holes**, set **Mode** to **Intersect** and apply. The
intersection consists of two separate solids, one per arm. The empty
slot contributes no material. Switch back to **Cut** or undo.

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
| Fitted | Original rational patches with shared cubic spline trims. The fit is checked at samples against a 0.000001 mm target |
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
   areas with tanh-sinh quadrature. Samples cluster at both ends of
   each strip, resolving steep changes near external contact.
   Group shells by connectivity and assign negative shells to the smallest
   enclosing positive shell. Keep tessellation out of STEP serialization.

## Independent face coordinates

If there is no common sweep direction, or intersections between extended
supports exceed the 256-station budget, Rust processes each face in its
own coordinates. This covers three independent drill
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
   seams at intermediate vertices so adjacent triangles meet. Triangulate
   planar patches along their two monotone boundaries, keeping diagonals
   inside concave trims. STEP and volume are independent of preview sampling.

## Intersecting rational roofs

Choose **Spline pair** for two surfaces with different degrees and
weights. Switching the union to a cut leaves the lens between the
surfaces. Save the JSON for editing. A trimmed roof cannot yet be
reimported as a parametric feature from STEP.

Rust solves for the two surface parameters separately at each projected
point, using first derivatives and Newton iteration. It traces the zero
of the height difference across triangles in the first operand’s XY frame.
For single-span patches with identical XY control points, weights and
bases, or a single-span patch against a level roof, the solver also
searches for small islands between stations. It subdivides the signed
homogeneous height difference in Bernstein form. A strictly monotone
direction excludes an interior extremum. A box entirely on the opposite
side of the rim supplies a sample for the tracing and preview grids.
Unresolved extrema at depth 16, more than 4096 visited boxes, or more
than 12 inserted stations per axis trigger rejection. This supplements
sampling and does not certify the number of loops on general surfaces.

Crossed edges share solved vertices. A second grid checks the number of
loops. The solver refines cubic spans against sampled height residuals on
both surfaces and an estimate of displacement normal to the trim. This
is a numerical fit. There is no certified global error bound.

Each loop uses four shared STEP edges. The two incident faces traverse
the same edges in opposite directions. The export preserves both rational
control nets in assembly coordinates. Rust integrates the height difference
using the fitted boundary and Gaussian quadrature. Changing preview
resolution leaves the STEP and integration inputs unchanged.

Supported configurations include the following.

- Parallel roofs with the same rectangular footprint and base can form
  unions, intersections and differences. A rectangular extrusion can
  provide a flat roof. Outer walls remain level. Disconnected inner
  regions are allowed.
- Facing roofs can intersect or cut when the second roof covers the first
  in projection and both bases clear the opposite control nets. The
  regression case includes a tilted cubic surface over a quadratic roof.
- For matching projected nets and weights, or a level surface, signed
  height coefficients can establish containment. Single-span patches
  also use recursive subdivision. A certified point tangency or coincident
  pair retains one exact roof for union and intersection. An empty cut
  is rejected before commit.
- Skew circular cylinders distinguish external point contact from a gap.
  A positive shell with a 0.00001 mm overlap survives the volume check.
  A zero-volume intersection is rejected.

This fast path uses closed, unnested contours away from the rim. The
surface arrangement below handles open seams and different placements.

## Wall cuts and repeated operations

A through tool with planar or circular walls parallel to the roof axis
can cut or intersect the roof when its caps span the control hull.
Rust keeps the original rational surface and the new line and arc
footprint. Further through cuts use that footprint. Two pieces of the
same roof in the same frame also support union, cut and intersection.
The volume integral uses the actual circular arcs. Each wall shares
a fitted cubic edge with the roof in STEP.

A single lens between two roofs can be split by one active planar wall
of a convex through prism. The wall must cross the seam twice and leave
a region visible from the preview fan center. Rust locates both crossings
in the cubic spans and refines them on the original sheets. It closes
the open seam with two separate curves that meet at those same vertices.
For inclined tools the solver first checks that both constant-weight
nets have regular projections in the cutter frame. When more walls are
active, the kernel can rebuild the full arrangement. These paths report
`fitted`. The tolerance refers to sampled residuals. Exact-only edits
and unsupported follow-up edits on fitted surfaces fail before commit.

Closed ruled spline inputs can also describe a section that folds back
in projection. Use two control columns related by a perpendicular
translation and repeat the first row at the end. The section accepts
joined linear or rational quadratic Bezier spans, with clamped knots
or exterior seam knots. The kernel checks the conic weights and tangent
lengths before recovering exact lines and circles. It rejects crossing
sections, warped sweeps and other conics. Parallel extrusions distinguish
side, vertex and cap contact from gaps by testing the finite sections.

## Intersections in independent surface frames

The arrangement solver retains the Boolean expression, source feature
IDs, oriented planes, cylinders and rational patches from each operand.
A placement moves these supports together. A later cut, intersection or
union recomputes the active trims from the original predicates, including
when both operands are previous results. Display triangles and previously
fitted STEP curves do not define the new material boundary.

1. Merge coincident supports, preserving predicate senses. Each roof has
   its own local XY projection and can have a varying rim. Relative roll,
   pitch, yaw and translation need no shared projection. A wrapped net can
   use joined degree 2–6 Bezier walls around a convex section. Each wall
   must project regularly between two straight rails, bulge outwards and
   stay behind its neighbors' chord planes. Repeat the first control row
   at the seam, using full multiplicity at the joins.
2. Trace each support pair and correct the samples on both surfaces.
   At another support crossing, solve all three equations together. For
   a cylinder, split the periodic parameter into two charts and retain a
   shared edge at each chart boundary.
3. Evaluate the expression on the four sides of each crossing. Keep a
   convex or concave edge where one or three sectors contain material.
   Reject opposite occupied sectors. Compare connectivity on two grids,
   fit the retained curves and require opposite edge uses, closed wires,
   consistent hole orientation and finite signed shell volumes.
4. Integrate the outward flux of `(position − center) / 3` over each
   support. This vector field has divergence one. Plane and cylinder
   contributions use boundary integrals. Rational faces use signed fan
   quadrature over the chart. STEP shares each edge between both faces.

The result reports `fitted`, even when some individual edges are exact.
Two finite searches and sampled residuals do not certify root isolation
or the global fitting error. Very small components, coincident intervals,
singular tangencies, self-intersections and general periodic surfaces
that cannot be divided into these charts remain limitations. The solver
rejects ambiguous ownership of voids among several shells. Its budgets
are 96 input predicates, 36 distinct geometric supports, 1,000 retained
edges and 60,000 curve controls. Exact-only edits cannot use this path.
Unsupported initial combinations may use the legacy faceted path if
permitted. Check the reported quality.

## Scope

The section kernel handles parallel sweeps and compatible transverse
cuts first. The two spatial paths accept finite cylinders, planar stock,
layers and holes. For mixed line and circular-arc contours, Rust replaces
each arc with its chord, then toggles membership in its circular segment.
Full circles are handled directly.

Convex chord polygons use the intersection of their interior half-spaces.
For concave contours, pairs of adjacent edge lines define angular regions
at the vertices. Combining their membership by parity cancels the portions
of each line beyond the chord. This preserves the original face references
and avoids adding planes along triangulation diagonals.

Spatial limits include 128 profile edges per converted operand, 32
supports per expression and 1,800 strips or patches. The common sweep
allows 256 stations and the face path allows 512 events per chart.
Workbench mesh limits also apply. Near-tangencies, slivers and ambiguous
stitches can still cause rejection. Backtracking collinear chords remain unsupported.
General STEP reimport is tracked separately in #179.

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
python scripts/verify-booleans.py target/Boolean-Lab.html target/debug/examples/boolean_check target/splines --spline
```

Use a separate environment with `cadquery-ocp` for the second stage.

```sh
python scripts/check-boolean-step.py target/boolean176
python scripts/check-boolean-step.py target/splines
```

[Limits](../fixtures/boolean176/limits.json) are fixed before comparison.
The [results](../evidence/studio/boolean176.json) give volumes in mm³.
For long equal-radius cylinders centered at the crossing, a section has
area `4(r² − y²) / sin(θ)`. Its integral is `16r³ / (3 sin(θ))`.
For three mutually perpendicular cylinders of equal radius centered at
the crossing, the common volume is `8(2 − √2)r³`. Inclusion-exclusion
gives the union. Other cases use elementary volumes or independent solid
constructions.

The [clevis and grazing fixtures](../fixtures/boolean176/clevis.json)
check two cases where a small error can be hard to see.

- The drill crosses 40 mm of stock along X. The shared volume is
  `40π(4 mm)² / sin(82°)` with lengths in mm. Moving the drill into
  the curved slot wall changes the intersection to a bounded trim.
- Perpendicular cylinders with radii 10 mm and 6 mm overlap by
  0.1 to 0.0001 mm. The verifier independently integrates the product
  of their chord lengths by Simpson quadrature. For both cut and union,
  the inferred loss must match the overlap within 0.1% of that overlap.

The star profiles stress the station budget. A 23° bore passes through
6 mm of material in both a six-point and a ten-point star. Each profile
has alternating radii of 12 and 25 mm. Its area for `n` points is
`300n sin(π/n)` mm², and the removed volume is `24π / cos(23°)` mm³.

The suite compares 88 designs in native Rust and offline Chromium. It also
reopens five browser exports from the examples, including the edited block
and the two separate sections of the pin.
The comparator checks raw STEP edge incidence before reading, validates
the reopened topology, counts solids and integrates each signed volume.
The standalone HTML, exports and renders stay outside the repository.

The [spline and contact results](../evidence/studio/spline176.json) cover
15 additional native/browser pairs and two workbench exports. The independent
reader checks the distance from 65 samples per spline edge to each incident
surface. Eleven pairs use analytic or independently
integrated reference volumes. For the weighted union and cut, tilted pair
and double-loop cut, the comparator builds an independent Boolean with
OCCT on two separately exported untrimmed operands. The comparator runs
after the offline tests in a separate environment.

The additional `subgrid` regression cuts a quadratic crown with a level
roof 0.003 mm below its maximum. The lens radius is about 0.155 mm.
Both original grids have strictly negative gaps at every station.
The verifier integrates the positive height difference independently
by integrating one coordinate analytically and using a sine substitution
on the other. It compares both hosts at the existing tolerances.

The wall regressions use analytic area moments of a disk and symmetry
of the crown. A notch removes half a disk at a straight wall. The
inclined seam fixture uses two crowns related by inversion about
(0, 0, 9) mm. Every plane through this center halves the lens volume.
The periodic cylinder case uses the same perpendicular-cylinder formula
as the primitive test. The folded section has area 300 mm² before the
3 mm radius bore. Contact controls include a tangent pair, a cap joint
and a 0.001 mm gap.

The arrangement cases also exercise all three modes for an offset
weighted patch and for a pair with different local axes. Their reference
solids come from independent OCCT operations on the untrimmed inputs.
For the open seam, opposite slopes of ±0.15 give a gap of 0.30x and
2,400 mm³ on the positive half. The center rectangle and circular bore
use independent polynomial moments. Rejoining the removed piece must
restore the lens. The wrapped cubic case integrates the four Bernstein
controls of each wall and subtracts a through bore.
