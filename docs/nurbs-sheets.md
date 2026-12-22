# Editing periodic and trimmed NURBS sheets

In Studio choose **Surface**, then **Sleeve**, **Torus** or **Loft**. Create
the feature. Drag the orange points on the parameter map, including the
copies across a turquoise seam. Expand a loop for numeric U and V entry,
vertex insertion, vertex removal or deletion of the entire opening. **Add
opening** appends a rectangle that you can reshape before committing. Change
**Chord error mm** or a control's coordinates and weight, then **Apply &
rebuild**. The report describes the last committed mesh.

**Save design** keeps the editable sheet in version 1 JSON. Reopening it
recomputes the display. The sheet can be translated and rotated freely.
It has no solid volume or collision shape. A design containing sheets
cannot be sent to the solid STEP writer or machine simulator, even when
it also contains solids. This prevents accidental omission. Use the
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
  an implicitly closed polygonal hole. Begin in [0,1) on each periodic axis.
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

## Mesh guarantees and limits

The mesher works on a normalized grid with spacing 1e-12. It cuts the
parameter domain at knots and trim events, including translated copies
across seams. Adjacent cells share the same edge vertices. Each pass
marks edges globally within a sheet, including both copies of every seam.
Neighboring triangles then split on exactly the marked edges. A final
incidence check requires opposing uses on every seam and paired interior
edge. The exposed parameter length must match the clamped borders and
authored openings to within 1e-8. Separate sheets are meshed independently.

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
set -o pipefail
cargo test --locked -p forma-core --lib spline::sheet -- --nocapture --test-threads=1 | tee target/sheet177.log
bash scripts/build-browser.sh
FORMA_WORKBENCH=1 node bindings/studio/build.mjs target/Surface.html
python -I scripts/verify-surfaces.py target/Surface.html target/sheet177.log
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
and rollback after an invalid edit.
