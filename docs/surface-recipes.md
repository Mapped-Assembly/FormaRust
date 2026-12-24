# Editable surface recipes

Open [the brushed plate](../fixtures/surface-recipes/brush.json) with Design::edit
or CadDocument.edit. Both accept the same revision, JSON request and preview flag.
A node without a finish keeps the legacy wire format. Save the returned nodes as
a load command. Use finish to assign or replace a recipe on one node, clear_finish
to remove it, and undo or redo to traverse committed states. For a single numeric
edit use set with a pointer such as /finish/layers/0/pitch_mm. Use the current
revision when addressing an array index. Replace and load replace complete nodes.

In Studio, select an output solid or editable sheet and expand **Surface recipe**.
Choose a target and preset, then **Assign finish**. Change the values and use **Apply & rebuild**.
The same numeric fields are available to the local model for preview.

A minimal assignment to the extrusion in the example follows.

~~~json
{"op":"finish","id":2,"recipe":{"version":1,"seed":73,"layers":[
  {"id":"grain","target":"end_cap","effect":"brush","pitch_mm":2,"angle_deg":30,"roughness":0.42}
]}}
~~~

- The node ID owns the recipe. Targets are part for an output solid, start_cap
  or end_cap for the sketch or terminal face of an extrusion, or sheet for an
  editable surface. These are semantic names. No triangle indices are persisted.
- Layer IDs are unique within the owner and use 1–64 ASCII letters, digits,
  underscores or hyphens. Layers compose in array order. A mask references an
  earlier layer on the same target. Cross-target references and cycles fail.
- Pitch is in mm (0.001 through 1,000,000), angle in degrees (−360 through 360)
  relative to the local tangent, and roughness in [0,1]. Seed is an unsigned
  integer up to the workbench limit of 1,000,000. finish_phase returns turns
  from FNV-1a over the little-endian u32 seed and layer ID, divided by 2^32.
  Reuse the same seed and ID to share phase across parts.
- At most 32 layers per node and 256 per design. The 512,000 byte edit bound
  also applies to the canonical reload request of a finished design.
- Version 1 stores appearance intent only. Unknown effects including cuts are
  rejected. Use a separate detail feature for physical geometry.
  STEP exports geometry alone.

## Reproduce

From the repository root with wasm-bindgen CLI 0.2.108 installed, run

~~~sh
cargo test --locked -p forma-core --lib workbench::finish
cargo build --locked -p forma-wasm --target wasm32-unknown-unknown
wasm-bindgen --target nodejs --out-dir target/finish-node target/wasm32-unknown-unknown/debug/forma_wasm.wasm
node scripts/test-surface-recipes.mjs target/finish-node/forma_wasm.js
~~~

Both paths expect grain phase 0.9431704373564571 turns and unchanged geometry
after a glaze edit. The 80 × 50 × 3 mm plate has volume 12,000 mm³. A cyclic
mask must leave revision 1 available for the next valid edit.
[Benchmark inputs](../fixtures/surface-recipes/benchmarks.json) pin initial
dimensions and comparison tolerances for #192. See the [acceptance bench](surface-acceptance.md)
for the published grip reference, image comparisons and geometry checks.

## Metric face anchors

Load [the curved plate](../fixtures/surface-recipes/plate.json) and open
**Surface recipe → Probe committed surface**. With V at 0.5, U at 0.65
falls in the opening. U at 1 measures 62.832 mm from the middle of the
120 mm radius, 60° plate. Edit Origin U or V and apply to change the reference.
The probe reads committed CAD data, independently of mesh vertices.

Both Design and the WASM CadDocument expose
`finish_sample(owner, layer_id, u, v)`. The JSON result contains the world
point in mm, normal, unit tangent in the direction of increasing pattern
coordinate, two local distances in mm, projected distance, total cycles and
fractional phase. Set `origin_uv` to a normalized pair on the layer. Omission
uses [0.5, 0.5]. Explicit origins are validated after the geometry builds.

| Target | UV convention | Distance |
| --- | --- | --- |
| start_cap, end_cap | Rectangle or circle bounding box | Scaled X and signed Y. The lower cap flips Y to match its outward normal. Samples outside a circle fail. |
| cylinder | Circular extrusion, U turns from +X, V along height | Signed angular travel times current radius, axial distance |
| sheet | Authored rational surface domain | Follow U at the origin V, then V at destination U. Integrate tangent speed on each knot span. |

A periodic axis uses the nearest parameter copy with displacement in
[-0.5, 0.5). This keeps equivalent seam samples identical. The chart has
a cut opposite the origin. A nonintegral number of pitches around a closed
loop cannot tile continuously there. For a general sheet the path lengths
are exact only up to quadrature error. Coordinate lines need not be
orthogonal. No global isometry, shortest geodesic or distortion bound is
claimed. The quadrature compares one interval against its halves to 1e-7 mm
per accepted interval with a seven-level refinement bound. A failed
convergence check returns an error. Trimmed regions mask samples without
shortening the path across a hole.

References follow the owner ID and face role through dimension, pose and
tessellation edits. A removed owner cannot be sampled. One direct straight or annular
detail retains the source chart. A single chain of pocket, opening and subtractive Boolean operations
can split a finished extrusion. Keep the original owner ID. Its chart stays
fixed in stock coordinates and covers every surviving fragment, even on
disconnected solids. Newly exposed walls and pocket floors are neutral.
Samples on removed material fail and removed texels have zero coverage.
An ambiguous branch, competing recipe or entirely removed support fails
the edit. The cutter can use any profile accepted by the Boolean solver.

For a retained solid, point probes, layer stacks and texture baking evaluate
the original chart in world space, 0.0000004 mm inside the stock. This
one-sided test resolves coincident faces. Points within that tolerance of
an intersection can be ambiguous, especially near grazing cuts. Spatial
Booleans evaluate planes and cylinders with the retained set operations.
Parallel sections use the same predicates or line and circular-arc crossings
for larger sections. Freeform cuts with a retained surface program evaluate
its original fields, including NURBS heights. This is independent of preview
subdivisions and fitted STEP edges. The GLB itself always has triangles
and finite-resolution images.

A faceted Boolean can retain an independent material predicate. In that
case `boolean_result.coverage` is `source`. A query undoes each result
placement, evaluates both operands, and applies the original cut, union
or intersection. Moving profiles evaluate the section at the queried
height. Turned sections use radius and axial position in the tool frame.
A genuinely mesh-only result with no recoverable source fields reports
`faceted` coverage. No unique smooth surface can be inferred from those
vertices alone. A recipe still follows only a subtractive history.

Straight oblique sweeps of line profiles and polygonal lofts with parallel,
equally directed corresponding edges supply exact side planes and two caps.
Parity at reentrant corners supports concave sections. The spatial arrangement
limit of 32 total supports applies across both operands. A bent path, twisted
wall or sampled circular profile is ineligible for this plane construction.

A separate solver accepts a single layer of convex polygonal or round
stock. The tool axis must align with the positive stock axis. Cuts can
cross either cap or both. Each hole has its own depth interval. A blind
hole ends with an uncoated face shared by preview and STEP topology.
A fully enclosed cut makes an inner STEP shell. Intersections keep the
overlap of the tool and stock depth intervals. Unions can extend above,
below or through both ends of the stock. Each projecting portion shares
its attachment wire with the stock and closes at the exposed end.
The restriction on finish inheritance to cuts still applies.
Its control hull must fit strictly inside the stock and stay separated
from prior holes. The tool can sweep a line and circular-arc contour along
a quadratic translation, interpolate circles with changing center and
radius, or loft a polygon with a certified convex twist. Intersections
retain the central material instead of cutting it away. STEP shares each
curved rail between adjacent rational B-spline walls. Volume integrates
the changing section area independently of the preview mesh.

In non-strict mode bent polygonal sweeps and certified convex twisted
lofts (up to 28 corresponding edges) can enter the general surface
arrangement, including side openings. Sweeps use quadratic graphs.
Each rotating loft edge has a positive projected length along the
bisector of its endpoint directions. Its wall is an exact rational graph
with fitted intersection curves. A failed fit can fall back to
the mesh solver. Use exact mode to reject an unavailable exact solution. A faceted fallback
does not guarantee STEP export.

An indexed cutter uses a feature with `kind: "mesh"`, `vertices` in mm
and zero-based `triangles`. Supply one closed outward genus-zero shell,
at most 2048 vertices and 4096 triangles. The importer handles matching
parallel polygon rings with perpendicular walls, or convex polyhedra with
at most 96 distinct planes. Solver budgets still apply. Other shells
are rejected. There is no automatic smoothing or mesh finish chart.

The importer checks the first triangle normal and its three edge directions
against all triangles. For a rotated prism it aligns the two caps and
matches corresponding columns within 1e-9 mm per axial or radial test.
The reported bound includes this alignment adjustment.

For a convex prism of at least six sides, optional positive
`cylinder_tolerance_mm` requests replacement with a cylinder about the
mean of the rim vertices. Its radius is the maximum vertex distance.
The error bound includes the distance down to the closest edge line.
An over-budget request rejects the edit. Inspect `recovered_supports`
on the scene body by source node ID. A Boolean with cylinder replacement
reports `quality: "reconstructed"` and `solver_quality` for the replacement
geometry. Strict Boolean mode applies to that explicitly requested geometry.

Whole-part recipes, solver placements, mated solids and arbitrary profile caps
have no unique supported chart.
Invalid samples, singular endpoint frames and origins inside holes report
errors. A full node replacement supplies its own recipe as in version 1.

~~~sh
cargo test --locked -p forma-core --lib workbench::finish
cargo build --locked -p forma-wasm --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir target/metric target/wasm32-unknown-unknown/debug/forma_wasm.wasm
node scripts/test-surface-anchors.mjs target/metric
~~~

The browser binding test uses the independent inverse circular parameter
formula to locate the point 2 mm along the center arc. It requires one cycle
within 1e-6 at 120 and 150 mm radii and 0.2 and 0.05 mm display tolerances.

## Filtered material samples

Load [the four-finish plate](../fixtures/surface-recipes/materials.json) in Studio.
Open **Surface recipe → Compare committed layers**. Pick a layer and sweep
the light. The inspector shades a curved reference sample with a common
light and camera. The probe samples the actual supported face. Changing the
preset resets pitch and roughness. Apply the edit to see the new result.
Choose **Isolated material** for one layer or **All layers on selected face**
for the composite UV map. The CAD viewport and STEP still show bare geometry.

| Effect | Signal | Pitch (mm) | Nominal roughness |
| --- | --- | ---: | ---: |
| polished | Faint single machining wave | 0.45 | 0.09 |
| brush | Four directional waves | 0.65 | 0.34 |
| polymer | Eight grain waves at seed-dependent angles | 0.52 | 0.51 |
| rubber | Three odd harmonics of a repeating ridge | 2 | 0.74 |

In Rust and WASM, `finish_channels(owner, id, u, v, footprint_mm)` returns
JSON with the world point in mm, world shading normal and these channels.

- `base_color` is linear RGB in [0, 1]. Metallic is 1 for both metals and
  0 otherwise. Perceptual roughness is clamped to [0.04, 1].
- `height_mm` is signed visual relief bounded by ±0.1 mm. The unit
  `normal_ts` uses negative height derivatives with +Z outward, +X along
  U and +Y along the outward normal crossed with +X. The angle points
  across the ridges, from +X toward +Y. Pitch measures one fundamental
  period along that direction. Grain mixtures need not repeat exactly.
- A zero footprint samples full detail. For a positive isotropic pixel width
  each wave fades smoothly between 0.25 and 0.5 cycles per pixel, including
  its slope and color variation. Footprints outside [0, 1e6] mm fail.

`finish_tile(owner, id, size, width_mm)` samples the tangent plane centered
on the layer origin. It returns eight floats per pixel in row-major order
from top left (RGB, metallic, roughness, tangent normal XYZ). Size is
1–256 per side and width is 0.001–1e6 mm. Filtering uses width / size.

After building the web bindings as above, run the following from the root.

~~~sh
node scripts/test-materials.mjs target/metric
npm ci --prefix bindings/studio
node bindings/studio/build-material-lab.mjs target/metric target/Finish-Study.html
~~~

Open the HTML offline in a browser with WebAssembly and DecompressionStream.
The automated comparison uses 96 pixels across 12 and 240 mm with a fixed
0.23 radian light angle, then moves the light to −0.6 radians. Each pair
of close views must differ by over 3 mean RGB levels. The distant normals
must flatten. A 90° yaw rotates the world normal and preserves local relief.
The bare and finished inspection packages must have identical CAD part
records and MJCF, including inertia, collision geometry and contact settings.
Inspection disables contacts and inherits default friction. This comparison
checks unchanged exported inputs and does not measure sliding behavior.

## Painted parts and markings

Load [the wear fixture](../fixtures/surface-recipes/wear.json). The 100 × 60 mm
sheet carries brushed steel, blue paint, a safety stripe and an F-189 stencil.
The last two layers reference the paint coverage. In **Surface recipe**, edit
the paint layer's **Edge wear** and **Wear variation**, apply the edit and
open **Compare committed layers**. Set wear to zero for the clean panel.

The optional `coating` object on a layer accepts the following fields.

| Field | Meaning |
| --- | --- |
| `color` | Override linear RGB with three values in [0,1]. Other channels come from the material. |
| `opacity` | Base coverage in [0,1], default 1. |
| `region_mm` | Left, bottom, width and height in the tangent chart relative to the layer origin. Left and bottom are inclusive. Width and height range from 0.001 to 1,000,000 mm. |
| `stencil` | Binary strings, top row first, fitted to the region. 1–64 equal-length rows, 1–256 columns. A 1 admits ink. |
| `wear_mm` | Smoothstep from zero coverage at a physical edge to full coverage at this distance. Zero disables wear. Maximum 1,000,000 mm. |
| `variation` | Value in [0,1] modulating wear width by up to ±95% using two bounded waves phased by seed and layer ID. |

Coverage multiplies opacity, region, stencil, wear and any earlier mask's
effective coverage. Layers on the same target composite bottom to top using
source-over. RGB, roughness, metallic and height use straight values weighted
by alpha. Normals are normalized after blending. A covered marking can
therefore expose a previously painted region when reordered. The angle
rotates material grain. Regions and stencils remain aligned to chart axes.

`finish_stack(owner, layer_id, u, v)` selects a face by layer ID and returns
all its composited channels, alpha and nearest edge distance in mm. Probes
in cutouts fail. `finish_map(owner, layer_id, width, height)` covers normalized
UV at pixel centers, top row first. Each dimension accepts 1–512. Pixels
contain the eight finish_tile floats followed by alpha. Holes have nine
zeroes. Material detail uses the larger pixel dimension for filtering.
Stencil and trim edges use point sampling.

Rectangle and disk caps, cylinder sidewalls and regular
NURBS sheets support baking. Each sheet uses a 129 × 129 grid of cumulative
chord lengths. Bilinear interpolation follows U along the origin row and
then V along the sample column. This approximates the quadrature probe and
can underresolve tight bends or highly concentrated knot spans. Texture
aspect and edge wear use the two centerline lengths. Trim membership uses
the authored curves. Distance to a curved trim is estimated from its flattened
segments. On periodic axes the bake follows the same nearest copy rule
as the probe. Trim distance considers adjacent copies, and a seam alone
does not count as a wear edge. A closed untrimmed sheet reports the largest
finite f64 for distance to an edge. A pattern whose pitch does not tile the
circumference can still jump at the half-turn branch of the distance field. The tessellator
keeps each triangle's parameter coordinates, including trim vertices.
GLB UVs come from those parameters, with normals and tangents from the
surface derivatives at each vertex.

~~~sh
cargo test --locked -p forma-core --lib workbench::finish
cargo build --locked -p forma-wasm --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir target/masks target/wasm32-unknown-unknown/debug/forma_wasm.wasm
node scripts/test-finish-masks.mjs target/masks
npm ci --prefix bindings/studio
node bindings/studio/build-material-lab.mjs target/masks target/Coating-Study.html wear
~~~

With variation off and 6 mm wear, expect metallic 1, 0.5 and 0 at 0, 3
and 6 mm from the left edge. Moving loop 7 over the F removes the sample
at UV (0.25, 0.5) and places (0.31, 0.5) 1 mm from the new rim. The offline
test also transfers the stack to the solid from materials.json and compares
the inspection MJCF and CAD part records with wear on and off.

The coating study embeds a Web Worker for WASM initialization, CAD edits,
map generation, shading and probes. The previous comparison stays visible
while rendering. Only the latest pending input is retained. Light and probe
changes reuse the current maps. To exercise rapid edits and check that seed
clicks return promptly, run this with Python Playwright and Chromium installed.

~~~sh
python scripts/verify-coating-study.py target/Coating-Study.html
~~~

## Physical panel lines and tread

Select an untrimmed extrusion, choose **Detail**, edit the pattern and apply.
A detail is a solid feature in the revision history. The pattern consumes
its source body and inherits the stock material unless explicitly overridden.
Keep the recipe on the source extrusion. The original chart covers
parallel groove floors, lands and tread crowns. Transverse risers use bare
stock. At a step boundary the probe selects the band. Circumferential
distance uses the original cylinder radius to preserve registration.
A separate placement or competing recipe on the successor, two detail
successors, or a consumed output without a live target fails explicitly.

~~~json
{"op":"add","node":{"id":3,"feature":{"kind":"detail","body":2,
  "pattern":{"profile":"straight","direction":"cut","width_mm":4,
  "depth_mm":2,"spacing_mm":12,"offset_mm":0,"count":1}}}}
~~~

| Profile | Stock | Rectangular section |
| --- | --- | --- |
| straight | Rectangle extrusion | Full Y span on the top face. Width along X, depth along Z. |
| annular | Circle extrusion | Full circumference. Width along Z, depth radial. |

Cut removes material and raise adds it. Count is 1–16. Offset shifts the
center of the array from the midpoint along the width axis. Spacing is
center to center. All dimensions are in millimeters. Leave at least
0.001 mm between repeats and at both ends, and at least 0.001 mm of
floor or core. Other supports, including previously trimmed stock, are
rejected. All checks run during preview and commit. Undo restores the
previous feature parameters. STEP preserves the solid geometry, while
the native document also preserves the pattern.

For each final detail body, the machine bundle includes a standalone
static MuJoCo collision model named `collision-<id>.xml`. It uses boxes
or cylinders for exact occupied sections in the solved pose, with metric
units converted to meters. Load one fixture at a time. The guided
inspection model still disables contact. Its mass and inertia come from
the tessellated mesh. Use analytic_volume for exact CAD volume.

### Reproduce

From the root, use wasm-bindgen CLI 0.2.108. The external verification
scripts use Python packages mujoco and cadquery-ocp respectively.

~~~sh
cargo test --locked -p forma-core --lib workbench::detail
cargo build --locked -p forma-wasm --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir target/detail target/wasm32-unknown-unknown/debug/forma_wasm.wasm
node scripts/test-physical-detail.mjs target/detail
python scripts/verify-detail-contact.py target/detail-results
python scripts/verify-detail-step.py target/detail-results
npm ci --prefix bindings/studio
node bindings/studio/build-material-lab.mjs target/detail target/Physical-Detail.html detail
~~~

Open the generated HTML offline with WebGL2 and Web Workers enabled.
The worker rebuilds the selected fixture, STEP and collision model.
Changing a dimension outside the supported region disables export until
a valid rebuild. The previous valid model stays on screen.

The [cover](../fixtures/surface-recipes/detail/cover.json) starts at
24,000 mm³ with a cosmetic stripe. A 4 × 50 × 2 mm physical cut removes
400 mm³ or 1.08 g at 2,700 kg/m³. The 2 mm diameter probe samples both
walls and the floor at 0.1 mm on either side of predicted contact.
The [engraving](../fixtures/surface-recipes/detail/engraving.json)
and [grip](../fixtures/surface-recipes/detail/grip.json) use 3 mm wide
bands at 1.5 mm radial depth. Change stock radius from 12 to 15 mm.
Check both radii against the volume of the original cylinder plus the
signed annulus volume times the repeat count.

## Portable finishes

Open the single HTML file in a browser with WebGL2, workers and gzip
DecompressionStream. Drag to orbit, scroll to zoom and move the light to see
the grain. Release the angle slider to rebake. **Save design** keeps all
workbench nodes and procedural recipes. **Open design** restores them, even
after reloading the page. **Save GLB** writes the exact bytes displayed by
Three.js GLTFLoader. Light, camera, budget and cache are session settings.

The Rust `Design::finish_glb(owner, layer_id, resolution, budget)` method
calls the same finish stack and map evaluator as the material editor.
The layer identifies the chart. All layers on it are baked in order.
The offline worker retains one result keyed by the complete node list,
owner, requested resolution and budget. Camera and lighting never rebake.
An edit during a bake queues only the latest state.

* One selected owner per GLB, with one chart on a regular sheet,
  rectangular or circular extrusion cap, or cylindrical wall. Other faces
  receive a separate neutral stock material. Mixed chart targets on the
  same owner and unsupported mappings fail explicitly.
* Millimetres become metres. Right-handed Z-up becomes Y-up via (X,Z,−Y).
  UV origin is the image's upper left. Tangent points along chart +U,
  increasing V points down, and tangent W is −1 (+1 on the start cap).
  Seams duplicate vertices. The sampler repeats on wrapped axes,
  clamps on open axes and uses trilinear minification.
* Three embedded RGBA8 PNGs carry sRGB base color with linear coverage
  alpha, linear (1, roughness, metallic, 1), and linear tangent normal
  (X, −Y, Z) scaled from [−1,1] to [0,1] with opaque alpha.
* Request 16–512 pixels on the long edge. The short edge rounds to the
  aspect ratio with a one-pixel minimum. Halve the long edge until the
  three decoded base levels fit (12 × width × height bytes), stopping at
  16 with an error if necessary. The budget excludes geometry, scratch
  buffers, encoded files, mipmaps and renderer memory. Read actual size
  and textureBytes from asset.extras. Fine grain can filter to a constant.
* GLB retains tessellation and sampled appearance. It loses exact geometry,
  procedural edits, other owners and simulation state. Normal detail adds
  no displacement or contact geometry. STEP stays geometry-only.

### Reproduce the offline check

Use wasm-bindgen CLI 0.2.108 and a wasm32-unknown-unknown Rust target.
From the repository root run

```sh
npm ci --prefix bindings/studio
cargo test --locked -p forma-core --lib workbench::finish
cargo build --locked --profile release --config 'profile.release.opt-level=1' -p forma-wasm --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir target/optimized target/wasm32-unknown-unknown/release/forma_wasm.wasm
node scripts/test-finish-glb.mjs target/optimized target/Portable-Finish.glb
python scripts/html/build.py --finish-wasm target/optimized --finish fixtures/surface-recipes/portable.json --output target/Portable-Finish.html
python -m pip install playwright psutil Pillow
python -m playwright install chromium
python scripts/html/verify_finish.py target/Portable-Finish.html target/Portable-Finish.glb
```

The 100 × 60 mm trimmed fixture should produce 256 × 154 at 512 KiB,
64 × 38 at 32 KiB and an error at one byte. Changing 20° to 75° should
change the decoded normal pixels. Reopening the saved design should
reproduce the edited GLB byte for byte. The Node check also exercises a
solid cap and a cylindrical seam. The offline browser check prints one
cold navigation to Ready, edit to Ready, worker time, file sizes, the sum
of Chromium process RSS sampled every 250 ms (shared pages can count
multiple times), and 60 animation frame intervals while moving the light.

### Reproduce the cut and periodic export checks

Use the repository's matching wasm-bindgen CLI and a Rust toolchain with
the wasm32-unknown-unknown target. The suite includes a split, a chained
cut, an angled hole, a pocket, a cylinder sliced along a chord, a cross-bore,
a rotated tapered loft, a concave oblique sweep, a quadratic NURBS cutter,
a sleeve trimmed across U and a torus periodic in U and V. Six additional
cases exercise curved and concave sweeps, a conical bore, a twisted loft,
two separated curved cuts and a side opening. Six more compare three
blind tools, a twisted side opening, and a prism with and without
cylinder reconstruction. The web checks
probe both sides of the hole, tilted bore, cross-bore and NURBS cut with
a 0.001 mm offset, and verify the two planar cutters by volume and painted
area. The cross-bore uses bounded non-conic trims (exact=false) for unequal cylinder radii.
With cadquery-ocp installed, run `python scripts/continuity/exchange.py target/cuts`
after both exports to validate the STEP files independently.

```sh
python scripts/continuity/prepare.py target/cuts
cargo run --locked -p forma-core --example cut_periodic -- target/cuts
cargo build --locked --release -p forma-wasm --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir target/web target/wasm32-unknown-unknown/release/forma_wasm.wasm
node scripts/continuity/check.mjs target/web target/cuts
npm ci --prefix bindings/studio
node bindings/studio/build-finish-export.mjs target/web target/cuts/paired.forma.json target/cuts.html target/cuts
```

The optional last argument adds editable examples from a directory. Save
STEP exports the full design geometry. Save GLB exports the selected finished
part. Save design retains editable recipes and history.
