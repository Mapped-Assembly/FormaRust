# Editing NURBS curves and trimmed sheets

In Studio choose **Surface**, then **Sleeve**, **Torus**, **Loft** or **Blade**. Create
the feature. Drag the orange points on the parameter map, including the
copies across a turquoise seam. Expand a loop for numeric U and V entry,
vertex insertion, vertex removal or deletion of the entire opening. **Add
opening** appends a rectangle that you can reshape before committing. Change
**Chord error mm** or a control's coordinates and weight, then **Apply &
rebuild**. The report describes the last committed mesh.

**Save design** keeps the editable sheet in version 1 JSON. Reopening it
recomputes the display. The sheet can be translated and rotated freely.
Use the
[solid NURBS feature](nurbs-refinement.md) for an extruded patch with
knot insertion and solid exchange.

## Data and edits

The [sleeve](../fixtures/surface177/sleeve.json) contains one weighted
surface with a seam-crossing opening. The [torus](../fixtures/surface177/torus.json)
has two periodic axes. The [asymmetric loft](../fixtures/surface177/loft.json)
is a quadratic tensor patch with a concave opening.

- A node with feature kind `surface` stores `surface.net[u][v]` as
  `[x_mm,y_mm,z_mm,weight]`. Weights lie in [0.001, 1000]. Each direction
  has at most 32 unique controls and must have more controls than its degree.
- For n controls of degree p, clamped directions use n+p+1 knots, including
  p+1 repetitions at each end. Degrees 1 through 6 are supported.
- Set `periodic` on either or both directions. Use degree 2 through 6 and
  n+2p+1 simple knots. Include p exterior knots on each side of the active
  period, with the interval pattern repeating after n spans. For example,
  a cubic ring of eight controls uses knots from -3 to 11 inclusive. Rust
  extends the net internally. Store each pole once.
- Trim points use normalized parameters on the active intervals. A loop is
  an implicitly closed hole. Begin in [0,1) on each periodic axis.
  Lift subsequent points across a seam, e.g. 0.92 to 1.08. The total span
  must be less than one period. Stay strictly inside each clamped interval.
  Holes must be disjoint, simple and non-nested. An edge lying along a
  periodic seam is unsupported. Use at most 12 loops and 128 vertices total.

A revision-checked transaction can create or replace a loop by its positive
ID. The examples modify the sleeve. Preview, undo and redo use the same
document path as ordinary feature replacements.

```json
{"op":"trim","id":1,"loop_id":1,"points":[[0.92,0.25],[1.08,0.32],[1.07,0.7],[0.93,0.75]]}
```

```json
{"op":"remove_trim","id":1,"loop_id":1}
```

## Curved trim loops

Each optional `handles[i]` describes the edge from vertex i to the next
vertex, wrapping at the end. Use `null` for a line or `[u,v,w]` for a
rational quadratic Bézier control with weight w. The two endpoint weights
are one. The handle array, if populated, must match the vertex count.
For a quarter ellipse the middle control lies at the intersection of
the endpoint tangents and its weight is √½.

```json
{"op":"trim","id":1,"loop_id":1,"points":[[0.85,0.5],[0.75,0.7],[0.65,0.5],[0.75,0.3]],"handles":[[0.85,0.7,0.7071067811865476],[0.65,0.7,0.7071067811865476],[0.65,0.3,0.7071067811865476],[0.85,0.3,0.7071067811865476]]}
```

Choose **Curve edge** to bend an edge, drag its blue control or enter the
weight numerically. **Insert after** splits the arc in homogeneous
coordinates while preserving its locus. Removing a vertex connects its
neighbors with a straight segment. Save the design to preserve the authored
UV domain, placement and feature IDs. Invalid weights and mismatched handle
counts fail before commit.

## Surface queries

Choose **Evaluate or probe surface** in the inspector. The native
`Design::surface_query(id, request)` and browser `CadDocument.surface_query`
take the same JSON string and query the last committed geometry in world
coordinates. Neither advances the revision. Results include normalized UV,
position, first partial derivatives and oriented unit normal.

| Request on the blade | Expected result |
| --- | --- |
| `{"op":"evaluate","uv":[0.5,0.5]}` | XYZ (40, 0, 10) mm |
| `{"op":"project","point":[39.6077677297,0,11.9611613514]}` | Center point, 2 mm away |
| `{"op":"intersect","controls":[[40,-4.5,6],[40,0,16],[40,4.5,6]]}` | Two hits at t = ½ ± 1/√18 |
| `{"op":"intersect","controls":[[62,0,-10],[62,0,40]]}` | No hits through the opening |

The independent [blade](../fixtures/surface177/blade.json) uses tapered
chord lengths, a twisted leading edge, quadratic camber and a weighted
span. With r = (u² + 0.75u(1−u)) / (1−0.5u(1−u)), the reference coordinates
are x = 80r, y = (12−6r)(2v−1), z = 16r + 3(2r−1)(2v−1) + 8v(1−v).
The ellipse has center (0.75, 0.5) and UV radii (0.1, 0.2).

Projection starts from a grid and knot spans, refines candidates with
the surface derivatives, and searches exposed borders and hole edges.

## Spatial curves and curve/sheet contacts

Choose **Curve** to start with a quarter circle, a periodic ring or the blade
section. Edit poles, weights, placement and chord error, then apply. Use
**Evaluate** to inspect a point and unit tangent or **Insert knot** to
refine the curve. For a reproducible overlap, open the blade JSON and add
**Blade section**. Select the blade in the tree and intersect it with curve
2. The ellipse removes the middle of the section.

The same revision-checked document transaction can create the probe.

```json
{"op":"add","node":{"id":2,"feature":{"kind":"curve","curve":{"axis":{"degree":2,"knots":[2,2,2,4,4,4]},"controls":[[0,0,2,1],[40,0,10,0.75],[80,0,18,1]],"tolerance_mm":0.05}}}}
```

Curve axes follow the clamped and periodic rules above. Evaluate curve 2
with `{"op":"evaluate","t":3}` to obtain its position, first derivative
and unit tangent. The active domain uses the original knots. Insert a
knot with `{"op":"insert_knot","id":2,"axis":"u","value":3.2}`.
Periodic refinement inserts corresponding knots in adjacent periods.
Only the viewport uses the adaptively sampled polyline.

On sheet 1, `{"op":"intersect","curve":2}` returns coincident ranges
[2, 3.3] and [3.7, 4], each with endpoint frames. Inline segments and
quadratic or cubic Bézier controls still use [0, 1]. Isolated contacts
report `kind` (crossing or tangent), `t`, UV and the surface frame.
At x = 40 the blade height is 10 − 2(y/9)². A segment from y = −3 to
7 at z = 10 is tangent at t = 0.3. Moving it up 1e-6 mm gives no
intersections and moving it down 1e-6 mm gives two crossings.

The solver samples 48 cells per nonempty knot span. It tracks projected
positions, brackets signed distances and stationary points and refines
transverse roots from multiple chart seeds. It clips common intervals at
the support and trim boundaries. The gap tolerance is 1e-9 mm and the
normal component threshold is 1e-8 of the curve speed. A search exceeding
450,000 refinement iterations or 256 events returns an error. This bounded
numerical method can miss very short overlaps, multiple extrema within a
cell or branches on folded surfaces. Projection has no global optimality
guarantee. Contacts here are between a curve and a sheet.

## STEP exchange

For sheet-only models the AP214 writer emits B-spline support surfaces,
advanced faces, outer and inner edge loops and shared seams. A 2D pcurve
and a 3D edge curve describe each trim. The writer splits the parameter
curve at knot crossings, composes the rational polynomials in homogeneous
Bernstein form and joins the spans. Display triangulation and chord error
do not enter the calculation. When necessary a periodic sheet starts at a
different knot so all holes fit the chart. Export fails if no such seam exists.

The reader reconstructs world-space control nets and trims. For its own
sheet profile it checks the regenerated geometry and reference graph,
allowing renumbering and reordering. It also reads independent AP214
models with an axis placement, one B-spline face per shell, a rectangular
support perimeter and optional interior loops. Line and single-span linear
or rational quadratic pcurves must have corresponding spatial B-spline
edges. The importer checks loop order, seam pairs, endpoints and samples
the 3D lift on every nonempty edge span to 1e-6 mm. A sampled check cannot
certify equality everywhere between samples.

Standalone curves use a geometrically bounded wireframe representation
with geometric curve sets. Supported inputs include polynomial and
rational B-splines and forward parameter-trimmed clamped curves.
Import assigns fresh IDs and resets display tolerance to 0.35 mm for
sheets and 0.05 mm for curves. A mixed design can be saved as JSON.
Export solids, sheets and curves separately. Curves and sheets have no
machine mass. Assemblies, general multi-face sewing, arbitrary outer
trims and partial periodic wireframe trims remain outside this profile.

## Mesh guarantees and limits

For display, curved segments are split until sampled deviations are at
most 0.002 in UV and one quarter of the requested tolerance in world
coordinates. This uses up to 512 trim vertices. Topology checks on these
polylines can miss sub-resolution contacts. The original arcs remain
available for queries and exchange.


The mesher works on a normalized grid with spacing 1e-12. It cuts the
parameter domain at knots and trim events, including translated copies
across seams. Adjacent cells share the same edge vertices. Each pass
marks edges globally within a sheet, including both copies of every seam.
Neighboring triangles then split on exactly the marked edges. A final
incidence check requires opposing uses on every seam and paired interior
edge. The exposed parameter length must match the clamped borders and
discretized openings to within 1e-8. Separate sheets are meshed independently.

The sampled error is the distance between a point on the rational surface
and its linear interpolation at edge quarters, edge midpoints and triangle
centroids. The orientation at each centroid must agree with the parametric
normal. This is a sampling criterion. It cannot certify a global maximum
or exclude self-intersections between samples. Unresolved cells, singular
samples and budget overruns reject the candidate edit. Per sheet the limits
are 14 passes, 20,000 triangles and 180,000 cached evaluations.

## Reproduce

Run from the repository root. Use a Python environment with Playwright and
Chromium, without CAD packages. Set CHROMIUM to a local executable if needed.
The browser build uses the repository's wasm-bindgen version.

```bash
set -eo pipefail
mkdir -p target
cargo test --locked -p forma-core --lib -- spline::sheet spline::path --nocapture --test-threads=1 | tee target/sheet177.log
cargo run --locked -p forma-core --example sheet_exchange -- target/sheet-step
bash scripts/build-browser.sh
FORMA_WORKBENCH=1 node bindings/studio/build.mjs target/Surface.html
python -I scripts/verify-surfaces.py target/Surface.html target/sheet177.log target/sheet-step
```

At 0.35 and 0.09 mm the native test counts oriented physical edges by
bit-identical endpoints, checks Euler characteristics of -1, 0 and 0 for the
sleeve, torus and loft, and requires a closed torus with zero exposed edges.
Seam positions and first derivatives must agree within 1e-9 at 33 stations.
The loft must retain 945 mm² projected area within 1e-6 mm². Its centroids
are checked against the explicit height polynomial. A separate case cuts
across both seams of a nonuniform torus.

The offline browser check requires matching triangle, boundary and seam
counts, sampled errors within 1e-9 mm, no network attempts and no page
errors. It exercises a wrapped handle, loop edits, undo, redo, JSON reopen
and rollback after an invalid edit. The four STEP exports must match
native bytes before and after browser reimport. The blade check also
exercises projection, two transverse roots and an empty crossing.

Use a separate Python environment with cadquery-ocp for the independent
audit. The production kernel and offline Studio require no CAD libraries.

```bash
python -I scripts/check-sheet-step.py target/sheet-step
python -I scripts/check-sheet-step.py target/sheet-step --reimport
python -I scripts/generate-spline-step.py target/sheet-step target/regenerated
diff -qr fixtures/surface177/occt target/regenerated
```

The independent audit checks face validity, wire counts, periodicity,
1,089 position and normal samples per surface and 33 points per edge.
The acceptance thresholds are 1e-8 mm for positions and spatial edges
and 1e-8 for unit normals and trim residuals. See the [offline measurements](../evidence/studio/surface177.json)
and [independent measurements](../evidence/studio/sheet-step177.json).


The [six STEP inputs](../fixtures/surface177/occt) use the Open CASCADE
7.9 writer. Four are independent re-encodings of the reference sheets.
The patch and circle are constructed directly in Open CASCADE with
parameter domains [2, 4]. The normalized patch has coordinates
(32u, 18v, 10u + 6v + 32u(1−u)v(1−v)). The circle must preserve its
parameter domain, orientation and 10 mm radius within 1e-8 mm at 33
stations. The [second audit](../evidence/studio/reimport177.json) reads
the Rust re-exports of all six files. The browser test also requires
byte-identical native and offline re-exports.
