# Foreign STEP solids and assemblies · #179

## Tested entities and units

The reader follows entity references. Schema names below identify the input
files tested here. They do not imply support for every entity in a schema.

| Input | AP203 · CONFIG_CONTROL_DESIGN | AP214 · AUTOMOTIVE_DESIGN | AP242 · MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF |
| --- | --- | --- | --- |
| Assembly | Nested repeated blocks | Nested repeated blocks and mapped pins | Nested repeated cylinders |
| Solid | `MANIFOLD_SOLID_BREP`, `PLANE`, `LINE` | Planes, cylinders, Cartesian trims, `BREP_WITH_VOIDS`, spline roofs | `MANIFOLD_SOLID_BREP`, `PLANE`, `CYLINDRICAL_SURFACE`, `LINE`, `CIRCLE` |
| Edge bindings | `SURFACE_CURVE` with planar `PCURVE` pairs | Direct edges and `TRIMMED_CURVE` | `SURFACE_CURVE` and `SEAM_CURVE` with `PCURVE` pairs |
| Length | `CONVERSION_BASED_UNIT` inch via `LENGTH_MEASURE_WITH_UNIT` (25.4 mm) | Millimetres, centimetres and inches, including mixed contexts | `SI_UNIT(.CENTI.,.METRE.)` (10 mm) |
| Standalone sheet | Untested | [B-spline faces and seams](../../docs/nurbs-sheets.md) | Untested |
| Standalone curve | Untested | [Spline wireframes](../../docs/nurbs-sheets.md) | Untested |

All three assembly profiles use `SHAPE_REPRESENTATION` and
`ADVANCED_BREP_SHAPE_REPRESENTATION`. The solid path checks the association
of each pcurve with an incident surface and its 2D representation context.
A seam must reference two distinct parameter curve entities on one surface.
The 3D edge drives reconstruction. These structural checks do not establish
pointwise agreement of UV and spatial curves. Mixed solid, sheet and wire
assemblies and preservation of protocol-specific metadata are outside scope.

Each product has one `SHAPE_DEFINITION_REPRESENTATION` bound through
`PRODUCT_DEFINITION_SHAPE` to a `PRODUCT_DEFINITION`. A
`CONTEXT_DEPENDENT_SHAPE_REPRESENTATION` joins a
`NEXT_ASSEMBLY_USAGE_OCCURRENCE` to a transformed child-to-parent shape
relationship. The two explicit `AXIS2_PLACEMENT_3D` frames on the
`ITEM_DEFINED_TRANSFORMATION` define target times inverse source.
Compose these transforms from the root to each solid. Reject ambiguous or
disconnected graphs, cycles, more than 16 levels, more than 1,024 expanded
product visits or more than 32 expanded solids.

Each assembly representation must declare one length unit. Scale the
source datum and solid using the child context and the target using the
parent context. Mixed contexts outside assemblies remain unsupported.

For `MAPPED_ITEM`, a shared `REPRESENTATION_MAP` names the child representation
and a source placement in its item list. Each occurrence supplies a target
placement. The root still requires a product binding. This profile accepts
explicit `AXIS2_PLACEMENT_3D` frames only. Transformation operators, scaling
and reflection are outside its scope.

## Assembly re-export

Each occurrence remains an independently placed stock node in the editor.
The first node carries a compact `step_assembly` definition graph through
JSON save, load and undo. It stores product and usage IDs and names,
child relationships, relative placements and local stock frames.
The writer rebuilds AP214 in millimetres from the current geometry. It
writes each shared definition once and emits explicit usage relationships.
STEP record numbers, original units, protocol-specific metadata and
feature history are outside this round-trip guarantee.

Mapped items become named usages. A mapped source without a product
binding receives a generated product ID. The two occurrences of the pin
share one cylindrical solid. Moving a single-solid leaf can change its
placement while keeping that definition shared. If edits make repeated
paths inconsistent, change the geometry of just one copy, or invalidate
the saved graph, the writer exports the current solids as a flat model.
It checks the graph against the live nodes before sharing any geometry.

Offline Studio compares the following counts through Open CASCADE on
both exports, in addition to checking volume, centroid and inertia.
For explicit assemblies the product IDs, names, occurrence IDs, names and
parent-child links must match the original file. For mapped pins the test
checks both names and the shared child after conversion to explicit usages.

| Input | Products | Usage links | Solid definitions | Placed solids |
| --- | ---: | ---: | ---: | ---: |
| Nested blocks, AP203 blocks, AP242 cylinders (each) | 3 | 4 | 1 | 4 |
| Mapped pins | 2 | 2 | 1 | 2 |
| Spline roofs | 2 | 2 | 1 | 2 |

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

## AP203 and AP242 nested assemblies

Both inputs were exported independently using Open CASCADE 7.8
`STEPControl_Writer` in AsIs mode with surface curves enabled. Set
`write.step.schema` and `write.step.unit` before creating the writer.
The AP203 creator and organization identifiers were anonymized.

| Fixture | Writer settings | Primitive in file units | Instances | Volume each (mm³) | Invalid variant |
| --- | --- | --- | ---: | ---: | --- |
| [ap203.step](ap203.step) | AP203, INCH | Box 0.8 × 0.4 × 0.3 | 4 | 1573.158144 | Bind a planar pcurve to the wrong face |
| [ap242.step](ap242.step) | AP242DIS, CM | Cylinder of radius 0.2 and height 0.9 | 4 | 36π | Repeat the same pcurve on both sides of the seam |

Build one pair with translations (0, 0.2, 0.1) and (3, 0.2, 0.1),
rotating the second primitive +90° about Z before translation. Place
that pair at (0, 0.2, 0.5) and again at (4, 3.2, 0.5) with a +30° X
rotation before translation. All translations use the file length unit.
The browser checks all four transformed centroids and volumes independently
on input, export and reopen. Re-export uses the AP214 assembly profile above.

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

## Trimmed, hollow and freeform solids

All five sources use AP214 millimetres and Open CASCADE 7.8 geometry
with surface curves off. Check each solid before export, after export
and after reopening. Require a valid independent B-rep, the expected
shell count and the same 1e-6 absolute tolerances as above.

| File | Solids | Shells per solid | Volume per solid (mm³) | Invalid variant for rollback |
| --- | ---: | ---: | ---: | --- |
| `slot.step` | 1 | 1 | 4717.876140341 | Swap the first trim's endpoint selectors |
| `hollow.step` | 1 | 3 | 33335.929429756 | Reverse a cavity's shell sense |
| `stacked.step` | 1 | 3 | 33643.805509808 | Remove the 0.125 mm wall between voids |
| `opposed.step` | 1 | 1 | 24029.203673205 | Shift the top bore to y = 19 so the floors overlap |
| `roof.step` | 2 | 1 | 1440 | Reverse the polynomial face |

- **Slot.** The 40 × 20 × 8 block has a through slot between (10, 10)
  and (30, 10) with radius 4 ends. The eight opening edges in the OCCT
  cut were explicitly wrapped in `TRIMMED_CURVE` records referencing
  their Cartesian endpoints. The area removed is 160 + 16π mm².
  The reader accepts same-sense Cartesian selectors on lines and circles,
  including reversed topological traversal. Parameter selectors, reversed
  basis trims and coincident selectors remain unsupported.
- **Hollow block.** Subtract vertical cylinders from 60 × 30 × 20 stock.
  All axes are at y = 15. At x = 10 use radius 4 through the part and
  radius 6 for the upper 5 mm. At x = 30 seal a radius 5 void from
  z = 4 to 16. At x = 48 seal a radius 4 void from z = 6 to 14.
  The volume removed is 848π mm³. Test both edge ownership and connectivity
  by swapping cavity caps and combining the two disconnected cavities
  in one shell. Section winding and axial extents supplement these tests.
- **Stacked cavities.** Keep the same stock, counterbore and first cavity.
  Move the radius 4 cavity to (30, 15) and set its height range to
  16.125–18 mm. The material volume is 36000 − 750π mm³. The two cavities
  overlap in projection, with a 0.125 mm wall between their caps. Lowering
  the upper cavity floor to 16 mm makes those caps touch. Every open
  section still looks valid, so this case tests the shared height directly.
- **Opposing blind bores.** Drill 10 mm into each side of a 40 × 32 × 20
  block using radius 5 cutters. The lower bore is at (20, 10) and the upper
  at (20, 20.125). Both floors lie at z = 10 with a lateral gap of 0.125 mm.
  The material volume is 25600 − 500π mm³. Overlap can leave this volume
  unchanged because the two floors have opposite normals.
- **Freeform pair.** Replace the top of a 20 × 12 × 5 box with a sewn
  biquadratic Bézier face. Raise the middle control of a regular 3 × 3
  grid by 9 mm. The height is 5 + 36u(1−u)v(1−v) on the unit square.
  Integrating height gives a mean of 6 mm. Integrating half its square
  gives a centroid height of 911/300 mm above the base. Place one copy
  at (0, 10, 3) and the other at (40, 10, 3) with a +90° X rotation.
  The reader accepts a single clamped polynomial or rational roof on
  a rectangular straight rim. Re-export may encode unit weights.
  Arbitrary trimmed spline networks remain outside this profile.

## Folded spline roofs

The solid reader requires a single height at each point inside the rectangular
rim. It extracts Bézier spans and bounds the signed XY Jacobian using the
Bernstein coefficients of its homogeneous numerator. Positive weights keep
the denominator positive. Mixed coefficients trigger midpoint subdivision,
alternating axes. A nonpositive corner or an unresolved bound after 40 levels
or 8,192 visited cells per roof rejects the import. This conservative
floating-point test can reject a nearly singular valid projection. It applies
to rectangular graph roofs, leaving general trimmed surfaces outside scope.

`invalid/fold.step` modifies the two-instance roof fixture. Its middle column
has y = 11.88 mm and the middle row has x = 0.2, 0.2 and 19.8 mm.
Weights at zero-based indices (0,0), (1,1) and (1,2) are 5.615962 and the
others are one. The projected Jacobian is negative near (0.33200286,
0.57428553) between integration nodes. Changing those weights to 5.61595
gives the valid native control. Tests repeat the check after knot insertion.
Offline Studio rejects the folded pair and preserves the preceding STEP
and property downloads byte for byte.

## Shell containment for parallel sections

For a sectional solid, the projected contours are constant between
consecutive wall heights. The reader chains lines and circular arcs by
shell, checks for boundary contact, and tests membership in both directions.
This catches a cavity that surrounds an exterior through-hole even when
the two boundaries never cross. Distinct cavities must be disjoint.

At each change in height, compare the two adjacent closed sections.
A cavity that ends on a counterbore shoulder or shares a cap with another
cavity fails before the shell identities are discarded. Native tests also
cover tangency, overlap, nested cavities and 0.001 mm positive clearances.
Only two adjacent sets of shell profiles are needed during the sweep.

Within one shell, the reader also compares coplanar cap faces before
reconstruction. It checks line and arc intersections and tests containment
in both directions. Shared vertices and edges must have matching STEP
identities. The limits are 1,200 trim pieces per cap and five million trim
pairs per solid. This covers opposing bore floors, leaving general surface
self-intersections and clearance between assembly instances outside the
tested profile.

## Opt-in edge healing

**Open STEP / JSON** and `Design::import_step` remain strict. In Studio
choose **Heal STEP ≤ 0.001 mm** to request repairs for one file. The choice
does not carry over to the next import. Native callers can use
`Design::import_step_with_healing(text, tolerance_mm)` and WASM callers can
use `read_step_with_healing(text, tolerance_mm)`. Both return a candidate
for the normal revision-checked load. Healing is limited to solids.

A positive, finite tolerance up to 0.001 mm applies after unit conversion.
At most 32 corrections are allowed per file. Both incident faces must
validate the correction. Repeated occurrences share the result for the same
solid and unit context. Each repair applies locally to the edge being read.

| Correction | Required evidence |
| --- | --- |
| `trim_selector` | The ordered Cartesian selector is within tolerance of its corresponding vertex and closer than half the endpoint separation. Use that vertex for the trim. |
| `line_origin` | Both endpoints are within tolerance of the support line and their perpendicular offsets agree within the kernel tolerance. Translate the line by their mean offset and check both endpoints again. |

Vertices, directions, radii and connectivity stay fixed. All remaining
surface, shell, intersection and property checks still apply. An excessive
correction or a failed check discards the candidate and its entire log.

Download **STEP properties ↓** before editing. The candidate's
`step_properties.healing` contains `tolerance_mm` and a `repairs` array.
Each entry identifies the correction kind, first expanded node ID, source
`EDGE_CURVE` and point record numbers, original and corrected coordinates
in local part millimetres, and displacement in millimetres. A clean opt-in
load has an empty array. Strict loads omit the healing field.

The offline test perturbs the slot selector by 0.0004 mm and a line by
0.0006 mm. Its healed export must match the clean export byte for byte.
The test then raises the line offset to 0.002 mm and checks rollback.
Native tests also perturb the AP203 block by 0.00003 inch (0.000762 mm)
and verify one correction across four placed instances.

## Geometric properties on solid import

`Design::import_step` returns `step_properties.solids` alongside the candidate
nodes. In Studio, use **STEP properties ↓** after a successful solid import.
Each report row identifies one imported node and gives these values.

| Field | Meaning |
| --- | --- |
| `volume_mm3` | Material volume after subtracting holes and voids |
| `centroid_mm` | Uniform-density centroid in world coordinates |
| `inertia_mm5` | Geometric inertia about that centroid, expressed in world axes, ordered xx, yy, zz, xy, xz, yz |

Off-diagonal entries use the inertia tensor sign convention, for example
−∫(x−cx)(y−cy) dV. To obtain kg·m², multiply by a uniform density in kg/m³
and by 10⁻¹⁵. No material is assumed. These measurements are per instance.
No aggregate assembly properties or corrections for inter-part overlap are
implied. The report is transient. Rejected loads leave it intact, and
successful edits clear it. Loading saved JSON cannot supply a trusted report.

Rust integrates signed line and arc boundaries through each layer, including
internal loops, and checks the resulting volume against sectional area.
For spline roofs it integrates vertical columns using the surface Jacobian
on each nonempty knot rectangle. The composite eight-point Gauss rule doubles
subdivisions from one to sixteen per axis. All ten raw moments must converge
within 1e-9 times the larger of one and the absolute estimates. There is a
limit of one million roof evaluations per import. Invalid or unconverged
properties reject the candidate. Centering precedes the world rotation,
so the inertia excludes the occurrence translation. Display tessellation
and the separate dynamics mass calculation are unchanged.

Native tests and the offline browser compare against `moments.json` for all
twenty solids. Within each fixture centroid X uniquely orders the instances.
Volume and centroid tolerances are 1e-6 mm³ and 1e-6 mm. The tolerance per
inertia component is 1e-6 mm⁵ plus 1e-8 times its absolute reference value.
The browser verifies both the first import and the reopened STEP, checks the
retained report byte for byte after a failed import, and checks invalidation
after a successful placement edit.

## Reproduce from the repository root

Run the native tests and build standalone Studio with the repository's
browser toolchain. Only the independent verifier uses Open CASCADE.

```sh
cargo test --locked -p forma-core --lib -- step spline
cargo run --locked -p forma-core --example sheet_exchange -- target/step-native
FORMA_WORKBENCH=1 bash scripts/build-studio.sh target/studio.html
python -m venv .clean
.clean/bin/python -m pip install playwright==1.62.0
.clean/bin/python -m playwright install --with-deps chromium --only-shell
.clean/bin/python scripts/verify-clean-step.py target/studio.html target/step-native target/step-clean
python -m venv .reference
.reference/bin/python -m pip install playwright==1.62.0 cadquery-ocp==7.8.1.1.post1
.reference/bin/python -m playwright install --with-deps chromium --only-shell
.reference/bin/python scripts/verify-kernel.py target/studio.html target/step179
```

Use fresh output directories. The first browser run loads the same standalone
HTML without Python CAD packages. It checks all nine solid inputs and
compares six foreign sheet and wire exports byte for byte with native Rust.
It also checks rollback for a missing reference, a mapping cycle, ambiguous
units, an inverted face, an unsupported surface and 33 expanded instances.
The second browser run uses the independent reader and includes the pump
cover, four-bar linkage and simulation regression. For a focused reference
comparison only, append `--assembly-only` to the last command.

The workflow archives the STEP
downloads, screenshot and per-solid measurements in `results.json`.


To regenerate the independent reference for review, run the following after
installing the comparison environment above. The generator uses OCCT
adaptive Gauss integration for the AP203 and AP242 primitives and
Gauss–Kronrod integration for the AP214 fixtures. CI reads the
pinned JSON and never overwrites it.

```sh
.reference/bin/python scripts/reference-step-moments.py > target/step179-reference.json
diff -u fixtures/step179/moments.json target/step179-reference.json
```
