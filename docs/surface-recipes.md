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
