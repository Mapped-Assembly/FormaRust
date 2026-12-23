# Editable surface recipes

Open [the brushed plate](../fixtures/surface-recipes/brush.json) with Design::edit
or CadDocument.edit. Both accept the same revision, JSON request and preview flag.
A node without a finish keeps the legacy wire format. Save the returned nodes as
a load command. Use finish to assign or replace a recipe on one node, clear_finish
to remove it, and undo or redo to traverse committed states. For a single numeric
edit use set with a pointer such as /finish/layers/0/pitch_mm. Use the current
revision when addressing an array index. Replace and load replace complete nodes.

In Studio, select an output solid or editable sheet and expand **Surface recipe**.
Choose a target and **Assign brush**. Change the values and use **Apply & rebuild**.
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
  rejected. Solid operations remain CAD features. Face tracking through topology
  changes (#187), texture evaluation (#188), mask evaluation (#189), physical
  features (#190) and rendered export (#191) are separate milestones.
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
dimensions and comparison tolerances for #192. Independent grip authorship,
image baselines and physical measurements remain outstanding.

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
tessellation edits. A removed owner cannot be sampled. Consuming a finished
body with a cut is conservatively rejected without a unique mapping. Clear
the finish before changing ownership. Whole-part recipes, solver placements,
mated solids and arbitrary profile caps have no unique supported chart.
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
