# Section and corner regression cases

These four fixtures use the same workbench document and STEP exporter on
native Rust and WebAssembly. They are in `fixtures/sections`.

| File | Geometry | Independent check |
|---|---|---|
| boss.json | Union of a tapered circular loft with a plate | Only the projecting 3 mm of frustum adds volume, 93π mm³ |
| void.json | Twisting square entirely inside stock | One solid with two shells, 1280 × 14/15 mm³ removed |
| corners.json | L profile with six axial radii and a shared 2 mm rim | Integrate the offset cross-section through both rounded rims |
| tilted.json | Indexed 16-sided cutter inclined 36.87° from vertical | 135π mm³ removed after opt-in cylinder fitting |

The moving-section solver needs positive depth overlap, aligned axes and
a certified interior footprint throughout the overlap. It can reject
overlapping envelopes, bosses that meet an existing projection, or
uncertain contacts. The ordinary Boolean fallback rules still apply.
A void has two inward-facing caps. Its bottom cap points up. The STEP
writer uses that orientation because tapered walls can have nonzero
vertical flux. See [surface recipes](surface-recipes.md) for mesh limits.

## Mixed radii

For a prism network fillet (corner 400001), optional `axial_radii` replaces
the uniform axial value with one radius per vertex in the kernel's
counterclockwise profile order, starting at the start of the first edge.
Both rims inherit `end_radius`, which defaults to `radius`. Set
`lower_rim_radius` to override the bottom. Their sum must be smaller than
the extrusion height. Each convex axial radius must accommodate both rims.
Concave arcs grow during the inset and can start smaller. Matching convex radii make
spherical corners. Other corners use toroidal transitions. Both adjacent
trims must fit on each original edge. Reselect after changing the order of
vertices, since array entries are positional. This applies to a single
polygonal prism loop, including reentrant corners.

## Reproduction

Run from the repository root with the wasm32 target and matching
wasm-bindgen CLI. Only the independent Python checks require cadquery-ocp.

```sh
cargo test --locked -p forma-core --lib workbench::
cargo run --locked -p forma-core --example sections -- target/sections
cargo build --locked -p forma-wasm --target wasm32-unknown-unknown --release
wasm-bindgen --target web --out-dir target/section-web target/wasm32-unknown-unknown/release/forma_wasm.wasm
node scripts/continuity/sections.mjs target/section-web target/sections
python scripts/continuity/sections.py target/sections
```

The independent checks require valid topology, expected shell counts
and absolute volume error below 0.0001 mm³. Cylinder fitting explicitly
changes the input surface. The allowed radial deviation is 0.12 mm,
including the chord sagitta. A 0.01 mm request must leave the previous
revision intact.
