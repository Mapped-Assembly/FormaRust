# Selecting and regenerating edge blends

In Studio, open one of the [six editable designs](../fixtures/blends178).
Select the fillet in the tree and edit its radius. To pick a new target in
3D, start a **Fillet** on the source solid and click a highlighted edge.
A circular pick selects the entire tangent chain, including all four
quadrants. Orbit if two edges overlap. On a box choose **Rolling corner**
in **Blend target** to highlight the three incident edges at each vertex.
The signs in the menu refer to the local stock axes before placement.

## Supported cases

| Fixture | Target and expected result |
|---|---|
| boss | Upper outer rim of a cylinder of radius 20 and height 12 mm. A 3 mm fillet removes material. |
| bore | Upper rim of an 8 mm radius through bore in that cylinder. The opening grows to radius 11 mm. |
| junction | Concave foot of an 8 mm radius boss on the 20 mm radius base. A 3 mm root fillet adds material. |
| variable | Outer rim with 3 mm radius at local +X and 7 mm at −X. The radius returns continuously to 3 mm. |
| corner | Three edges meeting at the positive corner of a 40 × 30 × 20 mm box rotated about all three axes. A 3 mm sphere meets three tangent cylinder patches. |
| rail | Near edge of a cubic height profile swept across 24 mm. The section radius rises from 2 to 6 mm along 60 mm of travel. |

### Geometry

For a circular rim the kernel trims neighboring meridian segments by the
radius and inserts a tangent rational quadratic arc. It revolves the result
in four quadrants. **Variable radius** uses
`r(θ) = start + (end − start)(1 − cos θ)/2`. Multiplying the homogeneous
Bernstein polynomials gives degree-four angular rails. This preserves both
contact curves and a smooth circumferential seam. Clearance is checked
against the larger radius, the adjacent spans and other profile segments.

For a spline rail, the height profile must be a single clamped span swept
across a rectangular width. Either local X or Y can be the longitudinal
direction. The radius is affine in the longitudinal coordinate. The sweep
retains the rational weights and joins each quarter circle tangentially
to the wall and roof. This is a **section radius** in transverse planes.
It need not equal the radius in the edge's normal plane on a sloping rail.
The roof control heights and width bound the admissible radius.

A rolling corner requires one orthogonal box with no intervening cuts.
All three cylinders use the same radius. Their common sphere center is
one radius inside each selected plane. The radius must be smaller than
all three spans. Each new face shares a reversed boundary with its neighbor.
STEP stores rational tensor patches, shared spline edges, trimmed planes
and a spherical surface for the corner. The display mesh is checked for
two opposite uses of every edge. Its volume is approximate.

### Selection and recovery

The version 1 fillet accepts a source body and a numeric pick from that
body's `blend_edges`. The selectable handles map to `blend_refs`. A preview
or commit resolves the pick and writes `edge_ref` to the returned feature.
Save the returned nodes to preserve that binding. For example, the boss
fixture starts with this command after creating the extrusion.

```json
{"op":"add","node":{"id":3,"feature":{"kind":"fillet","body":2,"corner":100001,"radius":3}}}
```

On rebuild the stored reference takes precedence over the number. It
includes the body ID and one of the following descriptions.

- Circular chains use the ordered directions of the radius/height contour
  and the selected junction.
- Rolling corners use the three local side choices.
- Spline rails use the longitudinal axis and transverse side.
- Existing edge picks use normalized local endpoints and the edge count.
  Edge zero keeps its original all-axial behavior.

Missing or ambiguous references fail the transaction. Change the target
in the inspector to reselect it. Model clients can replace the feature
with a new pick and omit the old reference. For a topology-changing edit,
submit the revised nodes and replacement pick together in one load.
The last committed geometry remains available after a failed preview or
commit. Unrelated node order does not participate in the key. This is
conservative geometric matching. Some edits
that move individual features will require a new selection.

### Current boundaries

Circular stock must be coaxial, with a single connected material interval
per layer. A junction here is a stepped circular shoulder. Intersecting
pipe branches, arbitrary trimmed surface pairs, nonorthogonal multi-way
corners, multi-span freeform rails and chains of new blend features on
already blended shells remain open under #178. Keep the JSON design for
editing. The workbench STEP importer does not yet reconstruct these general
multi-face solids.

## Verification

Run from the repository root. Use a browser environment with Playwright
and Chromium and without installed CAD packages. Set CHROMIUM if needed.

```bash
cargo test --locked -p forma-core --lib -- workbench::blend workbench::tests::variable_blends workbench::tests::transverse_drilling workbench::tests::history --nocapture
cargo run --locked -p forma-core --example blend_exchange -- target/blends178
bash scripts/build-browser.sh
FORMA_WORKBENCH=1 node bindings/studio/build.mjs target/Blends.html
python -I scripts/verify-blends.py target/Blends.html target/blends178
```

The browser run checks native STEP bytes, edge binding, reopen, resize,
invalid radius rollback and undo/redo. In a separate environment with
cadquery-ocp, run the independent check.

```bash
python -I scripts/check-blends.py target/blends178
```

The independent check requires one valid solid, a small-edge and
self-intersection check, relative volume error under 1e-7, radius errors
under 1e-7 mm and tangent sine under 1e-7. Reference volumes integrate the
removed or added sections, independently of tessellation. The sample
checks do not certify arbitrary surfaces between stations.
