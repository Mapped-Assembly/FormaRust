# Forma Studio CAD workbench

Open **CAD workbench** in standalone [Studio](studio.md). Select **Bearing demo**
to load a 21-feature mounting plate and three turned parts. The plate has a
fillet, a center bore and four holes driven by one circle. Change the radius of
sketch 04, apply it and switch to **3D**. All four holes rebuild together.
Select extrusion 02 and increase its height from 10 to 14 mm. The upper three
bodies move with the plate. The cutting tools extend to Z = 21 mm.

Use **Save design** to download the versioned JSON document before moving
machines or opening another file. **Open** restores editable operations.
There is one best-effort local autosave per browser storage origin. File URL
storage can vary across browser profiles. Undo and redo apply to the open
session. The browser keeps up to 64 edits. Opening the demo or clearing the
canvas with **New** is also undoable.

## Draw a part

1. Choose **Line** and click consecutive endpoints on the XY plane. Switch to
   **Arc** for a curved segment. Click its endpoint and then a point on the
   arc. For a new arc pick the start first. Click the first vertex to finish
   a loop or use **Close profile** for a straight closing edge. A circle takes
   a center and rim. A rectangle takes opposite corners.
2. **Snap** uses existing profile vertices, circle centers, the origin and the
   selected grid. Snaps capture coordinates at draw time. Later features can
   share the same source sketch. Snapped points on separate sketches do not
   share persistent constraints.
3. Select the sketch in the tree to set driving dimensions. A path is a chain
   of lengths, absolute headings and signed sweeps. Changing a length moves
   later endpoints. Arc lengths in the inspector measure the chord. The
   closing segment is derived. Use zero sweep for a straight edge. A heading
   of 0 or 90 degrees sets a horizontal or vertical segment. Circles retain
   center and radius, rectangles center and size. There is no simultaneous
   solver for arbitrary relations between sketches.
4. Choose a solid tool. Change the inputs, use **Preview shape**, then create
   the feature. Select any earlier operation and **Apply & rebuild** to change
   it. Deleting a feature with live references fails. Update its consumers
   first. **STEP** exports all active components at their solved positions.

| Tool | Current domain |
| --- | --- |
| Extrude | One simple closed contour along positive Z |
| Revolve | One full turn about Z, using X plus offset as radius and Y as height |
| Sweep | Fixed section along a quadratic path with endpoint XY displacement, height and mid-path X bow |
| Loft | Two closed profiles, matched by edge order at different heights |
| Fillet and chamfer | One numbered corner or all vertical edges of a straight-sided extrusion |
| Boolean | Union, cut or intersection of two earlier solids in assembly coordinates |

The workbench uses faceted boundaries. Circles and revolutions have 48 segments.
The STEP writer emits planar advanced faces with shared edges, splits T junctions
and rejects open, non-manifold or negative shells. Fully enclosed cavities are
unsupported for export. Arbitrary tangencies, near-coincident faces, pathological
lofts and high-complexity Booleans may fail. Inspect any manufacturing export
independently. Limits include 96 nodes, 32 active bodies, 20,000 faces across
the tree and 6,000 vertices per exported body. Existing guided analytic STEP
exporters are independent of this path.

## Assemble

Select **Move XY** and drag a body. Each drag previews the solved assembly and
commits once on release. Use the placement inspector for Z and Euler rotations.
Use **Mate** on the child and pick an earlier body. References must point backward.
Stack centers the child over the reference and aligns its lower world Z bound
to the upper reference bound. Flush aligns lower world Z bounds. Both accept
offsets. Fixed and coaxial use the body's bounding center and datum frame.
Fixed applies relative translation and rotation in the reference frame.
Coaxial aligns local Z axes and allows axial offset and yaw. Clear XY offsets,
pitch and roll before choosing it. These are datum mates, without arbitrary face
picking or closed kinematic loops.

A bounding box check skips separated parts. For remaining pairs Rust clips
the actual faceted solids and reports common volume above 0.00001 mm³.
Clashes turn red. This is static inspection at the evaluated pose. Workbench
documents are distinct from guided machine checkpoints and simulation projects.

## Local editing

Select a feature, load a local GGUF in **Local model** and request a change
such as "Set width to 120 mm". Or select a sketch and choose **Extrude selected
sketch**. Check the proposed value and interference before accepting. The model
proposes one numeric parameter change or one extrusion per request. No model
runs when editing manually. Both paths call the same Rust document. No generated
code is executed. Proposals are checked against the current revision. A rejected
command leaves the document and undo stack unchanged.

## Reproduce

Use the build prerequisites in [Studio](studio.md), then run the following.

```bash
cargo test --locked -p forma-core workbench --lib
FORMA_WORKBENCH=1 bash scripts/build-studio.sh target/Forma-Workbench.html
python -m pip install playwright cadquery-ocp==7.8.1.1.post1
python -m playwright install chromium
python scripts/verify-workbench.py target/Forma-Workbench.html target/cad-run --model /path/to/qwen.gguf
```

Use a new output directory. Omit the model option to run the manual checks
alone. The browser test draws through the UI, measures exported STEP bodies
with a separate reader, tests history, moves a component, checks interference,
and compares the restored STEP byte for byte. The model test uses the Qwen2.5
0.5B Instruct Q4_K_M GGUF linked in the Studio guide. Other models can give
different answers. No native geometry service is needed.
