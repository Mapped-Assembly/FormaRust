# Forma Studio CAD workbench

Open **CAD workbench** in standalone [Studio](studio.md). Select **Bearing demo**
to load a 21-feature mounting plate and three turned parts. The plate has a
fillet, a center bore and four holes driven by one circle. Change the radius of
sketch 04, apply it and switch to **3D**. All four holes rebuild together.
Select extrusion 02 and increase its height from 10 to 14 mm. The upper three
bodies move with the plate. The cutting tools extend to Z = 21 mm.

Use **Save design** to download the versioned JSON document before moving
machines or opening another file. **Open STEP / JSON** restores editable operations from JSON.
Standalone sketches and individual machine drafts use separate local autosave keys. File URL
storage can vary across browser profiles. Undo and redo apply to the open
session. The browser keeps up to 64 edits. Opening the demo or clearing the
canvas with **New** is also undoable.

Save and autosave use the same compact JSON, including the simulation fixture.
Rust checks the complete reload command after normalizing the feature tree.
The limit is **512,000 UTF-8 bytes**, including default poses and resolved
edge references. The size on disk can differ because of whitespace, number
formatting and file metadata. Studio can read older indented JSON and STEP
files up to 8 MB. An edit or import that exceeds the reload limit leaves the
last accepted revision and its undo and redo history intact.

If a local draft fails to open, choose **Download draft** to keep the original
bytes. Autosave pauses while that draft is protected. Use **Save design** for
new work. Choose **Replace draft** and confirm only when you want the current
design to take its place. A machine with a separate saved draft also offers
**Restore draft**. Older builds sometimes stored machine drafts without a
project identifier. Use **Download older draft** in the side panel to recover
these files and inspect them before opening them in another machine.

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
| NURBS | Edit a rational B-spline roof over a rectangular solid with a level rim |
| Assembly | Solve a graph of rigid part constraints, including closed loops |
| Fillet | One highlighted edge, or all sharp axial corners with edge 0. Supports line–line, line–arc and arc–arc joins and individual rectilinear rims. See [curved rims, spline rails and rolling corners](edge-blends.md) |
| Chamfer | One numbered corner or all axial corners of a straight-sided extrusion |
| Boolean | Union, cut or intersection of two earlier solids in assembly coordinates |

## Analytic geometry and STEP interchange

Choose **Pump cover** for a 49-feature example. Four mounting ears join a
circular blank. Feature 12 rounds their roots. Two flats trim the flange.
A raised boss, stepped bearing seat, four counterbored holes and two rounded
passages complete the part. Change the root radius from 3.5 to 2.25 mm and
apply. **Undo** restores the previous body. **STEP ↓** writes a millimetre
AP214 file. **Open STEP / JSON** imports it as stock for new operations.
Save the JSON alongside the STEP to keep all sketches and construction history.

The inspector marks analytic solids and reports their integrated volumes.
Rust stores oriented lines and trimmed circles in sections at each height.
An extruded arc produces a cylindrical wall. A rectangular turning section
produces a cylinder or annulus. The kernel splits intersecting edges, keeps
boundaries separating material from empty space and removes interior caps.
It computes area by summing signed chord triangles and circular segments.
Analytic STEP uses shared oriented edges on planes and cylinders. The browser
draws a separate mesh with up to 96 chords per circle. The face count in
the inspector describes that mesh.

- Union, intersection and cut use these curves when the parts share a
  sweep axis, including opposite directions. Rust can resection rectilinear
  stock perpendicular to the original direction for transverse drilling.
  A cut completely inside a single connected solid can be exported with
  a reversed inner shell. For sectional parts with cavities in several
  disconnected solids, separate the pieces first.
- Select **37° port** for an editable oblique cut through a hollow barrel.
  The [spatial Boolean kernel](spatial-booleans.md) intersects planar
  and cylindrical faces in assembly coordinates. It stores shared trims
  and integrates volume independently of the preview. **Exact only**
  accepts analytic trims such as ellipses and rejects unsupported edits
  atomically. Clearing it permits bounded spline trims or faceted clipping
  on unsupported inputs. Check the quality field before exporting.
  Older documents without `exact` also permit both paths. Use the design
  JSON to reopen spatial cuts in Forma. Its STEP importer still requires
  the supported section or rectangular roof layout.
- Select **3-axis block** to inspect three perpendicular bores in a
  rounded billet. Select **Y bore radius**, change it from 6 to 7 mm,
  then apply. The final through cut regenerates where all three bores
  meet. **Undo** restores the original block. Save the editable JSON
  to retain the three drills and their placements.
- Select **Fillet** and click an edge or choose a **Blend target**. A
  circular pick follows the entire tangent rim. On boxes a rolling corner
  selects three edges together. Variable radii are available on straight
  axial edges of polygonal prisms, coaxial rims and supported spline
  rails. Save the JSON document to retain the selected reference. See
  [edge blends](edge-blends.md) for examples, limits and recovery.
- **NURBS** creates a clamped bicubic patch. Change the height or weight of
  an interior control point and apply. The JSON feature stores independent
  degrees (1–6), knots on [0, 1], and an increasing rectangular grid of up
  to 16 × 16 controls in [x, y, z, weight] order. The rim must be level
  and all heights and weights positive. The inspector uses mesh volume
  for these solids and variable fillets. Subdivisions (4–56) control the
  patch mesh used for display and physics. STEP uses the rational surface
  independently of mesh resolution. Periodic patches remain unsupported.
- Select **Spline pair** to combine a weighted quadratic crown with a
  cubic recess. The union has one closed trim. Change **Mode** to
  **Cut** and apply to isolate the part of the crown above the recess.
  **Undo** restores the union. Enabling **Exact only** rejects this
  fitted intersection. The [solver notes](spatial-booleans.md) describe
  supported placements and the accuracy checks. Save the design JSON
  to reopen the feature history.
- STEP input supports [tested AP203, AP214 and AP242 profiles](../fixtures/step179/README.md).
  Nested products and mapped occurrences can mix units across representation
  contexts. Each context needs one unambiguous length unit. The reader
  scales origins before applying the child and parent rotations.
  Free-standing solids require a consistent scale.
- Solids can have planar and cylindrical faces, line and circle trims,
  seams, inner loops and oriented voids. Sectional solids require level end
  trims and a common extrusion direction per solid. A rectangular polynomial
  or rational roof can recover its control net. See [sheet and wire
  exchange](nurbs-sheets.md) for the separate AP214 spline profiles.
  Arbitrary trimmed spline solids and variable-fillet reconstruction remain
  outside this profile. Save design JSON to preserve feature history.
- **STEP ↓** regenerates AP214 in millimetres. Compatible assemblies retain
  product identities, occurrence links and shared geometry. Divergent
  copies export as flat solids. **Open STEP / JSON** is strict.
  **Heal STEP ≤ 0.001 mm** opts in for one file and allows up to 32
  selector or line corrections. Use **STEP properties ↓** before editing
  for the repair log, volume, centroid and geometric inertia. Failed imports
  leave the previous model and report intact.
- Coordinates and intersections use floating point with a nominal
  0.0000001 mm positional tolerance. Point contacts, tiny slivers,
  near-coincident surfaces and oversize fillets may fail. Check a
  manufacturing export independently. Limits include 8 MB STEP input,
  40 layers, 600 edges per section, 96 nodes, 32 active bodies, 20,000
  display faces per feature and 100,000 across the tree. Faceted export
  also has a 6,000-vertex limit per body.

Run the [offline interchange test](../scripts/verify-kernel.py) on a fresh
standalone build with Playwright and cadquery-ocp installed in the test
environment. Open Cascade is an independent test reader and fixture writer.
The standalone application uses Rust/WASM for CAD and STEP.

```sh
bash scripts/build-browser.sh
FORMA_WORKBENCH=1 node bindings/studio/build.mjs target/Forma-Kernel.html
python scripts/verify-kernel.py target/Forma-Kernel.html target/kernel-run
```

The [test record](../evidence/studio/kernel.json) covers the original and
rewritten STEP, a radius edit and rollback, a picked rim, a transverse bore
and rigid inspection of the imported cover. It also checks a sealed cavity,
an inch-based foreign solid, a variable fillet, an editable rational patch
and four driven poses of a closed linkage. The fixture spins the solid for
inspection. It does not model fluid flow.

## Assemble

**Four-bar** loads four links with four pin joints. Change the angle in
constraint 1 and apply to solve the closed loop. The report shows the
remaining degrees of freedom (DOF), iterations and largest positional
residual. Remove that angle and apply to release one DOF. Undo restores
the driven pose.

Choose **Assembly** to constrain existing active solids in one simultaneous
solve. Ground at least one part, choose the bodies for each relation and
set their local point offsets and axes. The local origin is the center of
the initial world bounding box, with axes from the part frame. Use mm and
degrees. Constraints are stored in a final assembly feature. This solver
requires free parent placement on the input parts.

| Relation | Effect |
| --- | --- |
| Coincident, distance | Match points or set separation |
| Parallel, perpendicular, angle | Align directed unit axes, make them orthogonal or set their included angle from 0 to 180 degrees |
| Plane | Align normals and set signed normal distance |
| Concentric, revolute | Align directed axes on one line, with revolute also matching the two points |
| Prismatic, fixed | Align axes and a derived transverse basis, allowing axial motion only for prismatic |

The bounded least-squares solve uses the starting pose to choose a nearby
branch. It supports 16 moving parts and 96 constraints. DOF is a local
Jacobian rank estimate over participating ungrounded parts. Singularities
and very poor initial guesses can prevent convergence. A failed solve
lists unsatisfied relations and preserves the last accepted design.
Solved poses feed interference inspection and STEP export. Simulation
supports **Rigid inspection** of the solved assembly. It does not yet
turn the relation graph into driven MuJoCo joints. The guided generator
continues to use its own orthogonal mate search.

### Ordered parent mates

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

A bounding box check skips separated parts. For remaining pairs Rust reports common volume above 0.00001 mm³ using
the analytic section kernel when compatible and mesh clipping otherwise.
Clashes turn red. This is static inspection at the evaluated pose. The simulation uses the fixture rules below.

## Edit a generated machine and rerun it

Open a standalone Studio build with a finished checkpoint and click **Run
saved machine**. For a fresh build select a local GGUF, choose **Linear
carriage · X**, then **Try an example** and **Build and simulate**. The
following brief also works with **Choose from brief**.

> Design a mechanical linear positioning stage. Start with a solid steel base 260 mm wide, 110 mm high and 16 mm thick. Mount an aluminum carriage 100 mm wide, 80 mm high and 22 mm thick on the top face of the base with a shallow rectangular pocket. Centre the carriage on the base.

1. After the run, click **Edit machine**. In the feature tree select sketch
   03 for the carriage. Change Width from 100 to 140 mm and choose **Apply &
   rebuild**. Keep the bed at 260 mm.
2. Select Pocket 05. Set Depth to 8 mm and apply. Choose **3D** to see it.
3. Keep **Linear · X** and click **Simulate**. Studio creates a separate
   project, recompiles the solved design and starts the new run at home.
   **Run JSON** contains the observed positions. **Editable design** saves
   the feature tree with the fixture. **Previous revision** opens the source.
   Each project can be reopened and edited without loading the GGUF again.

The accepted example has a 50 × 40 × 5.5 mm pocket. With the two edits,
the moving mass rises from 445.5 to 622.08 g. The guide limit falls from
±72 to ±54 mm. Studio commands 90% of each integer limit, rounded toward
zero, so the measured turnarounds should move from ±64 to ±48 mm. A pocket
without a floor or a carriage leaving zero travel must fail. See the
[offline test record](../evidence/studio/unified-workbench.json).

### What is regenerated

Rust translates supported guided components to editable stock sketches,
extrusions, top-face pockets and openings. The bed is recentered in XY and
Rust checks the home poses and volumes against the accepted audit. The original
journal remains intact. The workbench can also simulate a manually authored
document. New stock defaults to aluminum. A derived feature inherits its
source material unless overridden. Set **Material** in the inspector to change
density. Densities are nominal assumptions.

**Simulate** uses the current applied features. It rejects pending operations,
interference and disconnected shells within one component. Rust emits STEP solids
and triangulates the solved display mesh for MuJoCo. Curved parts have a
small mass and inertia approximation from this tessellation. Signed tetrahedron
integration supplies each body's mass, center of mass and full central inertia
tensor, preserving the effects of removed material. The mesh is used for
display. The ideal guides and external rigid fixture disable contact response.
The same Studio compiler regenerates the drives, action sequence, artifact
hashes and configuration pins. Reopening a revision reconstructs these outputs
from its saved design. A new run starts at home because the geometry and
configuration can change.

### Fixture scope

Guided import requires unturned rectangular stock, rectangular cuts and one
top support per mounted part. A patterned cut becomes individually editable
openings or pockets. Profiled machines, the carousel, side mates and catalog
parts retain their original simulation path. Workbench models can include
other supported solid features. Use **Rigid inspection** to carry all active
solids together on an external spindle. For a stage, order components from
the bed upward and center each on its predecessor. Linear and index fixtures
drive the second solid. XY and XYC fixtures drive the next two or three
solids, respectively. Higher layers move as a rigid payload. Bounds, swept
rotary radii and a conservative material-overlap test must permit the motion.
These are prescribed fixture tests. They do not infer arbitrary mechanisms,
test contact forces or establish manufacturing tolerances.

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


For a fresh offline machine generation, manual edit and simulation round trip,
use the same dependencies and a fresh output directory.

```bash
bash scripts/build-studio.sh target/Studio.html
python scripts/verify-unified-studio.py target/Studio.html target/live --model /path/to/qwen.gguf
node bindings/studio/build.mjs target/Studio-with-stage.html target/live/checkpoint.json
python scripts/verify-unified-studio.py target/Studio-with-stage.html target/saved
```

The second run exercises the embedded checkpoint without weights. Both runs
validate independent STEP volumes, the MJCF inertial frame, movement receipts,
per-file digests and source preservation in an offline browser profile.
