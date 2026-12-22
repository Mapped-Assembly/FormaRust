# Refining an editable NURBS surface

Create a NURBS feature in the workbench and apply it. Select the feature,
open **Refine control net** and enter a parameter strictly between 0 and 1.
**Insert U** adds one control row. **Insert V** adds one column. The inspector
shows the new dimensions, polynomial degrees and interior knots, including
repeats. Apply any pending dimension changes before refining. After insertion,
change a control height or weight to reshape the surface locally.

The same revision-checked command is available to native and browser clients.

```json
{"op":"insert_knot","id":1,"axis":"u","value":0.375}
```

The command inserts one knot along each parallel control polygon using
Boehm's algorithm in homogeneous coordinates. The represented patch keeps its
parameterization, positions and derivatives to floating-point accuracy. Its
control coordinates, serialized design and STEP bytes change. The document
retains the feature ID. The editor rebuilds dependent features before commit.
Preview leaves the published revision untouched. Undo and redo include the
control net and knot vectors together.

## Supported inputs

- Clamped degree 1–6 patches over rectangular stock, with positive weights
  and a regular XY projection. A direction permits at most 16 controls.
  Interior multiplicity cannot exceed degree. A new distinct knot must be
  separated from existing knots by at least 1e-9 in parameter space.
- Weighted insertion can move interior XY controls off a rectangular grid.
  The perimeter must still project to four straight sides. The existing
  0.001 mm control spacing checks and positive control-cell orientation
  checks apply after refinement. Very close knots or highly distorted
  nets can therefore fail even when mathematically insertable.
- Save the JSON for the full history of features. STEP reimport here covers
  a rational roof with four straight, level boundary edges. Closed sweeps,
  general periodic charts and reimport of fitted trim loops are outside
  this operation. Further freeform work is tracked in #177.

## Reproduce

From the repository root, install the Studio dependencies and the matching
wasm-bindgen CLI as for the standard workbench build.

```sh
cargo test --locked -p forma-core --lib knot
bash scripts/build-browser.sh
FORMA_WORKBENCH=1 node bindings/studio/build.mjs target/Refine.html
python scripts/verify-refinement.py target/refinement --html target/Refine.html
```

Use Playwright with Chromium in a Python environment without CAD packages.
The optional CHROMIUM environment variable selects the browser executable.
The offline test starts from the built-in weighted cubic, inserts U at 0.375
and V at 0.625, rejects an endpoint, checks undo and redo, reopens the STEP
and edits a new control. It also refines the first input of **Spline pair**.
The fitted union must retain the original surface IDs and trim count and
agree in volume to 1e-8 relative. In a separate environment with cadquery-ocp, run

```sh
python scripts/verify-refinement.py target/refinement
```

The independent reader checks valid solids and samples 33 × 33 parameter
positions including both inserted knots. Maximum position error must stay
within 1e-8 mm and the unit-normal vector difference within 1e-8. After the
deliberate edit, displacement must exceed 0.01 mm. Native tests also cover
a rational quarter circle of radius 10 mm, repeated interior knots, first
derivatives, rejected edits and a rotated STEP round trip.

For periodic directions and editable openings, see [NURBS sheets](nurbs-sheets.md).
