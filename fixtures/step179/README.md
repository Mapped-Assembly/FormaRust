# Foreign STEP assemblies · #179

## Tested profile

| Input | Coverage |
| --- | --- |
| AP214 assembly | One root. Explicit rigid placements and repeated nested products. Nested product and mapped placements with millimetre, centimetre and inch contexts. |
| AP214 solid | Planar block and cylindrical pin, each a shared `MANIFOLD_SOLID_BREP`. The existing solid reader still determines allowed geometry. |
| Sheet and curve | Standalone [spline exchange](../../docs/nurbs-sheets.md) is separate. No mixed sheet or wire assemblies. |
| AP203 and AP242 | No assembly fixtures in this set yet. |

Each product has one `SHAPE_DEFINITION_REPRESENTATION` bound through
`PRODUCT_DEFINITION_SHAPE` to a `PRODUCT_DEFINITION`. A
`CONTEXT_DEPENDENT_SHAPE_REPRESENTATION` joins a
`NEXT_ASSEMBLY_USAGE_OCCURRENCE` to a transformed child-to-parent shape
relationship. The two explicit `AXIS2_PLACEMENT_3D` frames on the
`ITEM_DEFINED_TRANSFORMATION` define target times inverse source.
Compose these transforms from the root to each solid. Reject ambiguous or
disconnected graphs, cycles, more than 16 levels, more than 1,024 expanded
product visits or more than 32 expanded solids.

The result is flat imported stock with independent node IDs. Re-export
preserves world geometry. Original product hierarchy, labels and occurrence
IDs are not reconstructed. Each assembly representation must declare one length unit. Scale the
source datum and solid using the child context and the target using the
parent context. Mixed contexts outside assemblies remain unsupported.

For `MAPPED_ITEM`, a shared `REPRESENTATION_MAP` names the child representation
and a source placement in its item list. Each occurrence supplies a target
placement. The root still requires a product binding. This profile accepts
explicit `AXIS2_PLACEMENT_3D` frames only. Transformation operators, scaling
and reflection are outside its scope.

## Reference geometry

`nested-blocks.step` is an Open CASCADE 7.8 AP214 export using
`STEPControl_Writer` in AsIs mode with surface curves off. The underlying
shape is a single `BRepPrimAPI_MakeBox(8,4,3)` reused in two nested
compounds via located copies. Translations are in parent coordinates after
rotation about the local origin.

| Definition | First occurrence | Second occurrence |
| --- | --- | --- |
| Block within pair | (0, 2, 1) | (30, 2, 1), Z +90° |
| Pair within root | (0, 2, 5) | (30, 32, 5), X +30° |

Expect four disjoint solids of 96 mm³ each, 384 mm³ total. Native tests
check each world bounding box and volume before and after STEP reimport.
The independent reader checks validity, volume and transformed (4, 2, 1.5)
centroids on the source and both browser exports. Absolute tolerances are
1e-6 mm and 1e-6 mm³. A collinear placement must leave the previous export
byte-identical.

## Inch pins in a metric assembly

`mapped-pins.step` combines an Open CASCADE 7.8 AP214 cylinder export
(inch coordinates, surface curves off) with a hand-authored metric
representation and two mapped occurrences. The single source pin has
radius 0.125 in and length 0.5 in. Its conversion factor is 25.4 mm/in.
Expect two cylinders of radius 3.175 mm and length 12.7 mm, each with
analytic volume π × 3.175² × 12.7 ≈ 402.199061534 mm³.

| Direction | Base (mm) | Centroid (mm) |
| --- | --- | --- |
| +Z | (20, 10, 5) | (20, 10, 11.35) |
| +X | (50, 30, 8) | (56.35, 30, 8) |

The browser and independent reader use a zero source origin. The same
tolerances apply to both fixtures. Assigning inches and millimetres to
one context must fail without changing the open STEP export. Additional
native tests cover nested maps, cycles, centimetre product geometry and a
nonzero source datum. For that last case, the Rust check uses the analytic
target × inverse(source) result. Open CASCADE 7.8 applied the offset along
world Z for the rotated pin in a separate experiment, so that variant has
no independent parity claim.

## Reproduce from the repository root

Run the native tests and build standalone Studio with the repository's
browser toolchain. Only the independent verifier uses Open CASCADE.

```sh
cargo test --locked -p forma-core --lib workbench::kernel::read::assembly
FORMA_WORKBENCH=1 bash scripts/build-studio.sh target/studio.html
python -m venv .reference
.reference/bin/python -m pip install playwright==1.62.0 cadquery-ocp==7.8.1.1.post1
.reference/bin/python -m playwright install --with-deps chromium --only-shell
.reference/bin/python scripts/verify-kernel.py target/studio.html target/step179 --assembly-only
```

Use a fresh output directory for each run. The workflow archives the STEP
downloads, screenshot and per-solid measurements in `results.json`.
