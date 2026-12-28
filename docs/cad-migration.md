# Production CAD migration audit · #175 P0

FormaRust owns new CAD implementation. OpenCAD and OpenForma supply legacy
contracts and regression inputs. This inventory describes the path from
installed asset jobs to [native service publication](asset-publication.md#native-authoring). The packaged launcher uses [Rust exclusively](workspace-launcher.md#authoring-and-migration).

## Run from a FormaRust checkout

Use Git, Python 3.11+ and the repository Rust toolchain. Cargo needs the
locked crates in its cache for a disconnected run. The audit command
builds and starts its own Rust service and needs no legacy checkout or Python CAD packages.

```sh
# Linux setup in a virtual environment with the MuJoCo 4.1.0 wheel
python3 -m pip install --no-deps mujoco-core==4.1.0
lib=$(python3 -c "from importlib.metadata import distribution; print(distribution('mujoco-core').locate_file('mujoco/libmujoco.so.4.1.0'))")
export MUJOCO_DYNAMIC_LINK_DIR=$(mktemp -d)
ln -s "$lib" "$MUJOCO_DYNAMIC_LINK_DIR/libmujoco.so"
ln -s "$lib" "$MUJOCO_DYNAMIC_LINK_DIR/libmujoco.so.4.1.0"
export LD_LIBRARY_PATH="$MUJOCO_DYNAMIC_LINK_DIR:${LD_LIBRARY_PATH:-}"
python3 scripts/audit_cad_migration.py --output target/cad175/standalone.json
python3 -m unittest discover -s tests -p test_cad_migration.py -v
cargo test --locked -p forma-core --test solid_asset
```

To validate the snapshot against upstream sources, use separate clean
checkouts at the two immutable revisions below. CI does this after the
standalone run. The script parses source as data and never imports it.

```sh
git clone https://github.com/Mapped-Assembly/OpenCAD.git target/legacy/OpenCAD
git -C target/legacy/OpenCAD checkout --detach 656fce271cdaff9967e80a751b7ad9332014ad70
git clone https://github.com/Mapped-Assembly/OpenForma.git target/legacy/OpenForma
git -C target/legacy/OpenForma checkout --detach 26666335db42d6e5e7db6eb48f1e1bb6f542c906
python3 scripts/audit_cad_migration.py --require-retired --sources target/legacy --output target/cad175/verified.json
```

The default gate exits nonzero for inventory or fixture drift, a bad
classification, a failed positive probe or an unexpected rejection result.
`--require-retired` also fails for production dependencies or required
native contracts that still lack support. CI requires this strict check against both pinned sources. Installed archive checks remain separate.

## Native inspection and topology

Build with `cargo build --locked -p forma-service`. The same command is available
in the packaged service binary. Create a request using a trusted source digest.
This example uses a local #179 fixture to demonstrate discovery.

```sh
part=fixtures/step179/ap203.step
pin=$(sha256sum "$part" | cut -d' ' -f1)
printf '{"format":"step","sha256":"%s"}\n' "$pin" > target/query.json
target/debug/forma-service inspect-cad target/query.json < "$part"
printf '{"format":"step","sha256":"%s","bind":"root/child/1/child/0/solid/0","topology":true}\n' "$pin" > target/query.json
target/debug/forma-service inspect-cad target/query.json < "$part"
```

The request is read-only. It rejects source bytes over 16 MiB. Use the recorded
digest of an accepted revision when reopening a binding. A path uses zero-based
child and stock slots in the source definition graph. It is meaningful only
for that digest. Use `"bind":"single"` to require exactly one body. Inspect
the returned paths again after any source change.

* **STEP** uses the [#179 reader](../fixtures/step179/README.md) for closed
  sectional solids, including repeated placements. Independent unit contexts
  are converted to mm. Ambiguous length units, open shells, sheets, wires
  and spline roofs are outside this inspection profile. World bounds include
  trimmed circular extrema. Optional `bounds_mm` contains minimum and maximum
  XYZ triples for the whole file, checked to 0.000001 mm. Total volume sums
  placed occurrences, including any overlaps.
* **Sectional publication** reopens the generated STEP and compares the solid count,
  per-body and aggregate bounds and volumes against the native section graph
  before returning any artifacts. Volume tolerance is the larger of 0.000001
  mm³ and one part per billion. A failed read-back blocks the revision.
* **Topology** applies to one straight, single-layer prism with distinct
  oriented face normals. Faces use world normal components rounded to
  billionths. Edges use the pair of incident faces. Copy an ID from the
  incidence maps into `select` to check it on a pinned occurrence. A width
  change preserving directions keeps the same IDs. Rotation, splits and lost
  references require fresh selection. Repeated directions, curved walls and
  multiple layers are rejected. No general selector language is implied.
* **Binary STL** accepts `{"format":"binary_stl","sha256":"…","unit":"mm"}`
  with mm, cm or inch units. The result is an ordered triangle mesh in mm,
  limited to 100,000 facets. Invalid lengths, nonfinite values, degenerate
  triangles and normals opposing winding fail. No watertightness, analytic
  volume or contact guarantee follows from mesh import.

The audit adds inspection, assembly, physics, editable feature, geometry and generator probes to the 13 P0 cases. Its results
include a placed inch assembly, two disconnected solids, adjacency and an
inch STL triangle. It also tests failed pins, invalid units, open shells,
ambiguous occurrences, a split face, absent references and malformed facets.

## Assembly and kinematics

Run the native service on the [version-one example](../fixtures/cad175/assembly.json).
With jq installed, this evaluates both branches in a fresh process using
the document returned by the import.

```sh
cargo build --locked -p forma-service
target/debug/forma-service assembly < fixtures/cad175/assembly.json > target/imported.json
jq '{document, command: {op:"evaluate_kinematic_assembly",positions:{motor:0.25,feed:3}}}' \
  target/imported.json | target/debug/forma-service assembly
```

Send one JSON request with `document` and `command` on stdin. Save only the
returned `document` after success. An error exits nonzero without a replacement.
Evaluation returns a separate `solution` and leaves rest transforms intact.
Each invocation resolves the imported tree and verifies the bindings again.

| command.op | Additional fields |
| --- | --- |
| import | Supply the complete mechanical sidecar in document.mechanical. Omit joint_components to derive it or supply an exact map for validation. |
| create_assembly_mate | mate with id, type, entity_a and entity_b. Optional local points p and q in mm, local directions u and v (default +Z), and scalar value. |
| delete_assembly_mate | id of a stored mate |
| list_assembly_mates | Read document.mates from the response. |
| create_kinematic_joint | joint with id, type, parent_shape_id, child_shape_id, axis, origin_mm, unit, lower_limit and upper_limit. Optional axis_id binds a drive. |
| delete_kinematic_joint | id of an unbound leaf joint. The component returns to its rigid parent mount. Remove dependent joints and unbind drives first. |
| list_kinematic_joints | Read document.mechanical.kinematic_joints and the joint_components and axis_joints maps. |
| evaluate_kinematic_joint | id and value in the joint's declared unit |
| evaluate_kinematic_assembly | positions keyed by joint ID or drive axis. Omitted movable joints remain free within limits. |

Use distinct geometry occurrence IDs for repeated parts. The same definition
may appear in feature_refs on several components. The assembly_snapshot has
version 1, with child_ids pointing to component keys. Parent-local transforms
use translation_mm and unit rotation_quaternion_xyzw. The returned world map
contains each component origin and three rotated basis vectors in XYZ order.
Ground at least one root using document.grounded.

The mechanical tree uses direct parent-child joints. Fixed uses unit none
and zero limits. Revolute uses radian in the principal interval from −π to π.
Prismatic uses mm. Axis and pivot are parent-local. Unjointed children are
rigid mounts. Close loops through document.mates. Entity references identify
geometry occurrences, with explicit local datums. Coincident joins points,
distance measures point separation in mm, concentric joins oriented axes,
and parallel, perpendicular and angle constrain directions. Angle uses radians.
Translate face or edge selections into local datums before migration.

The [#180 solver](../fixtures/assembly180/README.md) computes a local solution
from the rest branch with the requested positions as seeds. Limits are 1 MiB
per request, 32 components, 16 moving bodies and 96 constraints including
mounts. This is rigid kinematics. It does not certify interference, loads or
collision geometry. The audit checks a 64 mm base and 36 mm arms under a
rotated parent, a rigid sensor and an independent slide. At both limits,
neutral and an interior command it compares all six world frames against
analytic poses within 0.00001 mm and 0.0000001 per unit direction vector.

## CAD to MuJoCo

The native `cad-machine` command uses the assembly document above. Supply a
STEP string, its SHA-256 and density in kg/m³ for each geometry occurrence
in `parts`. Build checks the pins, derives mass, centroid and inertia, generates
SI collision meshes and compiles the model with MuJoCo. Keep the returned
package digest separately as the trusted pin. Run verifies the package,
rebuilds it from source and simulates the regenerated model. The input limits
are 8 MiB for build and 32 MiB for run.

To reproduce the [physics fixture](../fixtures/cad175/physics.json) on Linux
after the audit, use jq and the same library environment.

```sh
bin=$PWD/target/debug
stage=$(mktemp -d)
(cd "$stage" && printf '%s' '{"schema_id":"forma.solid-asset/1","operations":[{"shape":"box","size":{"x_mm":10,"y_mm":20,"z_mm":10},"center":{}}]}' | "$bin/forma-solid" >receipt.json)
pin=$(sha256sum "$stage/model.step" | cut -d' ' -f1)
jq --rawfile step "$stage/model.step" --arg sha "$pin" \
  '{step:$step,sha256:$sha,density_kg_m3:2700} as $p | .parts={ground:$p,arm:$p,car:$p,stopper:$p}' \
  fixtures/cad175/physics.json > "$stage/input.json"
"$bin/forma-service" cad-machine build < "$stage/input.json" > "$stage/envelope.json"
package_pin=$(jq -r .sha256 "$stage/envelope.json")
"$bin/forma-service" cad-machine run "$package_pin" < "$stage/envelope.json"
```

The five exact classifications apply within this profile.

* **Convexity and mesh collision** require one straight convex STEP prism
  per component with at most 128 corners. Compare analytic volume with
  hull area times height. Reject cavities, curved walls and preview meshes.
* **Interference** checks neutral common volume for every pair including
  welded bodies. Touching is allowed. Overlap above 0.000001 mm³ fails.
* **Joint frames** support grounded trees with rigid mounts and directly
  driven hinges and slides. Transform parent-local axes and pivots into
  child frames. Ranges include zero and the target. Loops and mates are
  outside the dynamics profile.
* **Package replay** uses MuJoCo 4.1.0 for one second at 0.1 ms per step
  with zero gravity. The audit checks 5.4 g per part, principal inertia,
  a signed 0.5 radian arc, repeatability and contact. The carriage settles
  near 13.0025 mm against a stop at 13 mm and reaches 25 mm with the stop
  clear. MuJoCo contact is compliant. Neutral CAD checks do not bound
  transient penetration during motion.

## Editable features

Build the [solid worker](forma-solid.md) and run the pinned example.

```sh
cargo build --locked -p forma-core --bin forma-solid
target/debug/forma-solid features < fixtures/cad175/features.json > target/scene.json
jq '{op:"load",nodes}' target/scene.json > target/tree.json
jq '.[0].operation.profile.width=12' fixtures/cad175/features.json |
  target/debug/forma-solid features > target/edited.json
```

Keep the [source list](../fixtures/cad175/features.json) for associative
edits. Each row has a unique integer `id` from 1 through 999 and an
`operation` object tagged by `op`. References use earlier IDs. Coordinates
are mm, angles are degrees. The CLI accepts up to 64 KiB and returns a
Workbench scene and expanded nodes. The tree is a snapshot. Reapply the
source to propagate changes to generated instances. In Rust use
`workbench::editable::apply(&mut design, revision, input)` to preserve undo,
redo and stale revision checks. Invalid rebuilds leave the design intact.

| Operation | Supported inputs and limits |
| --- | --- |
| create_sketch | Supply plane XY, XZ or YZ, origin XYZ and a Workbench rectangle, circle or path profile. Dimensions, segment lengths and headings drive the loop. Optional hole_radius adds a centered through bore in rectangular stock. |
| extrude | Supply sketch_id and signed distance normal to the sketch. Positive normals are +Z, −Y and +X respectively. |
| revolve | Supply sketch_id for a rectangular XZ meridian and angle from 0.01 to 360. Local X is nonnegative radius and the axis is +Z through the sketch origin. |
| sweep | Supply sketch_id and displacement in local XYZ. A rectangle translates along one straight segment with positive local Z and fixed orientation. |
| loft | Supply profile_ids for two rectangular XY sketches ordered by increasing Z. Use common origin X and Y and profile offsets for lateral displacement. Corners match from local minimum X and Y. |
| boolean_intersection | Supply left and right IDs. Workbench exact mode rejects unavailable surfaces and zero-volume results. |
| fillet_edges and chamfer_edges | Supply shape_id for a rectangular extrusion and one axial edge named min_min, max_min, max_max or min_max in local XY. Use radius for a fillet or distance for equal setbacks. |
| linear_pattern | Supply shape_id for a simple extrusion, direction, spacing and count including the seed. |
| circular_pattern | Supply shape_id, axis_origin, signed Z axis_direction, angle and count. Full turns omit the duplicate seam. Partial turns include both ends. |
| mirror | Supply shape_id for an XY polygon extrusion, plane_origin and horizontal plane_normal. The reflected profile reverses winding. |

Patterns support 2–32 total instances subject to the 32 active body cap.
The seed retains its ID. Copy number i starts at 1 and has ID
`1000 * pattern_id + i`. A fixed_mate makes a copy of the extrusion
shape_id at offset XYZ in the parent frame. Use the mirror ID or an
occurrence ID as parent. Missing references fail the edit.

The other two contracts use the original solid specification. The audit
checks engraved glyph areas and 33 and 128 nested additions, compares
every ordered width, reopens each tree, checks identical STEP bytes and
attempts an invalid replacement. The wrong stock type and operation 129
must fail before creating files.

## Standalone geometry

Supply one `geometry` object in place of the `operations` array in a
`forma.solid-asset/1` declaration. Use the same input for native publication
or the [solid worker](forma-solid.md). Reapply the specification to edit
dimensions or orientation. Keep the Workbench tree for replay. The general
sectional STEP importer cannot recover all these surfaces.

```sh
bin=$PWD/target/debug/forma-solid
stage=$(mktemp -d)
jq '{schema_id:"forma.solid-asset/1",geometry:{origin:[1,2,3],axis:[0,3,4],operation:.torus}}' \
  fixtures/cad175/geometry.json | (cd "$stage" && "$bin")
```

The axis is normalized to local +Z. Local X follows world Y crossed with
that axis, using world X instead when the normalized Y component has
magnitude at least 0.9. Local Y completes a right-handed frame. Box stock
is centered in local XY and extends from zero to size[2]. Lengths are mm.

| Operation | Verified scope |
| --- | --- |
| create_sphere | Origin is the center. Supply radius. |
| create_cone | Origin is the first end center. Supply height and unequal radius1 and radius2. Either radius can be zero. |
| create_torus | Origin is the ring center. Supply major_radius greater than minor_radius. Both periodic seams share edges. |
| shell | Supply rectangular size XYZ, positive thickness and remove set to top, bottom or both. Remaining end walls use the same thickness. |
| draft | Supply size, angle in degrees and neutral_z within the stock. All four side walls taper inward toward +Z for positive angles. Their intersection with the neutral plane stays fixed. |
| offset_shape | Supply size and signed distance. All six faces move along their outward normals with sharp miter joins. Negative values shrink the box. |

Each declaration builds a single standalone feature. Chained Booleans,
arbitrary stock and arbitrary face selections are outside this route.
The older box/cylinder array still rejects a sphere token. Stock dimensions
and radii are bounded by the kernel and preview precision limits.

The [ten controls](../fixtures/cad175/geometry.json) exercise analytic volume,
bounds, STEP supports, display winding, replay and invalid input handling.
After the verified audit, run `python scripts/cad175/verify_geometry.py` in
a separate environment with cadquery-ocp 7.8.1.1.post1. CI runs that reader
in a separate job against the hashed exports. It checks topology, one
positive solid, volume within 0.000001 mm³ and bounds within 0.000001 mm.

## Mechanism and hardware generators

Use the native `forma-solid generate` command with one entry from the
[pinned inputs](../fixtures/cad175/generators.json). Use a fresh directory
for each run. The source object in the result is editable and can be
submitted directly to regenerate the model. STEP part numbers follow
the body list. Use the reference string as persistent identity across edits.

```sh
cargo build --locked -p forma-core --bin forma-solid
bin=$PWD/target/debug/forma-solid
stage=$(mktemp -d)
jq .hinge fixtures/cad175/generators.json |
  (cd "$stage" && "$bin" generate > result.json)
jq '.source.travel_deg=90 | .source' "$stage/result.json" > "$stage/edited.json"
mkdir "$stage/revision"
(cd "$stage/revision" && "$bin" generate < ../edited.json > result.json)
```

The worker takes explicit dimensions in mm and angles in degrees.
The report includes the input, body frames, oriented section loops and
behavior data. Output motion samples use radians. This CLI produces STEP
assemblies and JSON outside the single-solid asset publisher.

| Contract | Native scope and evidence |
| --- | --- |
| Spur gear pair | External gears with 18–120 teeth, shared module, pressure angle, backlash, width and optional circular bore. Reproduce the benchmark polygon with 12 intervals per involute flank and six chords per root and tip. The audit counts the teeth and checks crossings over 361 prescribed poses, including the wrap seam. A half-tooth phase error must cause interference. |
| Print-in-place hinge | Two outer sleeves and a captive moving center barrel with pin, caps and stop lands about X. Leaf roots clear the barrel and join only their own knuckles. This changes the legacy leaf geometry to avoid filling the bore. The worker checks common volume at steps of at most one degree through requested travel up to 150°. The fixture accepts 110° and detects a collision on the longer sweep. |
| Monolithic flexure | One continuous web between overlapping blocks. Keep the signed prescribed preview separate from the Euler–Bernoulli calculation. The latter assumes a fixed root, transverse point force at the free web end, uniform rectangular section and deflection at most 10% of the exposed span. Supply elastic modulus in MPa and force in N. |
| Hardware IR | Map rectangular envelopes to size_mm and position_mm triples, yaw to rz_deg and component identity to ref_des. The ordered list specifies top-down installation into a centered open tray. Check wall and swept component clearance with 0.1 mm lateral margin. Face seating is allowed. The audit rebuilds every prefix and rejects obstructed order and wall violations. |

These checks cover prescribed motion, sampled interference and a linear
beam model. They do not establish contact-driven torque transmission,
continuous collision freedom, fatigue life or print tolerances. Hardware
support covers tray and envelope placements only. Project-specific
cutouts, wiring and motion intents require separate modeling.

The independent CI job reopens the four assemblies and checks all nine
solid volumes against the Rust section integrals. The pinned Python
implementations remain reference inputs only.

## Decisions for the four exceptions

The [decision register](../fixtures/cad175/dispositions.json) assigns one
decision to each non-exact operation in the [capability inventory](../fixtures/cad175/operations.json).
The capability inventory still reports 60 exact, two unsupported and two
approximate contracts. A decision does not change measured capability.
The release policy keeps design intent, physical behavior and project
identity in scope. It retires two implementation interfaces and limits
two triangle outputs to display. A missing caller in the pinned checkout
alone is insufficient reason to retire a public operation.

### Retired interfaces and project recovery

Start from a [backed-up workspace](workspace-launcher.md#authoring-and-migration).
Record the original bundle, scene revision, asset IDs, version pins, hashes and
units. Perform conversion on a copy. Stop on any mismatch or unsupported
feature and leave the old pin in place.

* **kernel.get_native_shape** exposes a live backend object. A pointer cannot
  survive process restart or transfer to an offline browser. In the trusted
  original environment, export STEP per part plus an occurrence map containing
  units, placements and any face or edge selections. Retain the original
  document for history. Open supported STEP profiles, compare body count,
  dimensions, volume and placement, then rebind each selection explicitly.
  Do not transfer memory addresses or assume face numbers survived exchange.
  Keep projects needing unsupported topology on their original revision.
* **local_authoring.execute_model_py** runs Python during authoring. The
  standalone launcher accepts declarative data. Archive the complete v1
  directory including the executable source as inert provenance. Verify its
  original manifest before extracting specification.json. Map supported
  stock, additions and cuts into a [new v2 asset](asset-publication.md#native-authoring).
  Compare the regenerated STEP, material, volume and scene placement. Record
  the old and new pins and switch only after validation. For a custom script
  with no declarative equivalent, preserve the validated exports and wait for
  native feature support. Never execute embedded project code during import.

To roll back, revert the scene to the recorded original pin or restore the
untouched workspace with its matching bundle. Preserve newer revisions
separately. STEP exchange alone cannot recover parametric history.

### Preview-only outputs

* **export_stl** remains a binary display export. Keep STEP and the feature
  tree authoritative. Preserve an existing manufacturing mesh and its process
  tolerances until an equivalent output can be independently validated.
* **kernel.tessellate** supplies display triangles. Reject precision-dependent
  consumers that request an unverified deflection. Keep collision preparation
  under cad_mujoco.mesh_collision. The cylinder volume check below does not
  bound local chord error.

### Read the release result

Run the verified command above with `--require-retired` to reproduce the
strict check. The report includes `dispositions`, `decision_counts` and
`review_required` (remaining native blockers). The standalone audit checks
the same policy without fetching upstream sources. Duplicate decisions,
missing IDs, extra exceptions and blank migration paths fail either run.
To complete a native row, add a positive fixture and verified route, update
the capability classification and remove the matching pending entry together.
A rejection test alone cannot establish support. Changes to retired and
preview-only exceptions require updating the explicit audit allowlist.

## P5 production boundary

The [standalone wheel](../python/pyproject.toml) provides the CLI. Release builds
omit the compatibility feature. The old Python bridge lives in tests. Matching
v1 artifact names and v2 schema tags remain for integrity checks. The optional
water study converter runs outside the installed client. The [release matrix](../.github/workflows/release-wheel.yml)
tests actual archives separately from reference tools. No production dependency
paths remain in the reviewed source inventory. This does not establish parity
for the two retired interfaces.

## Historical P0 inventory before retirement

| Boundary | Observed dependency and responsibility | Migration decision |
| --- | --- | --- |
| Client | [Authoring](../tests/legacy_authoring.py) defaults `FORMA_CAD_BACKEND` to `occt`, checks the client and OpenForma versions and imports CadQuery. The [authoring extra](../python/pyproject.toml) uses `0.4.3+assetjobs.1` unless packaging overrides it. | Keep the adapter explicit during migration. The Rust service supports declarative generation and pinned edits. |
| Workspace and service | [Launcher](../python/forma_client/workspace.py) checks the Python worker only for `FORMA_WORKSPACE_AUTHORING=legacy`. [Service startup](../crates/forma-service/src/main.rs) enables native authoring with a durable workspace. [Executor](../crates/forma-service/src/http/executor.rs) dispatches the installed client only with an explicit interpreter. [run-forma](../scripts/run-forma.py) also calls the upstream workspace CLI. | Retire the remaining CLI and installation dependencies in P5. |
| Asset identity and publication | [OpenForma authoring](https://github.com/Mapped-Assembly/OpenForma/blob/26666335db42d6e5e7db6eb48f1e1bb6f542c906/forma_core/assets/local_authoring.py) reserves vN, runs generated source, checks reimported solids and writes the manifest last. [Service verification](../crates/forma-service/src/http/artifacts.rs) accepts native four-file and legacy five-file manifests. [Scene publication](../crates/forma-service/src/http/publications.rs) already verifies pins and applies placements in Rust. | Retain v1 compatibility. Native v2 preserves lineage and material labels without executable source. |
| Geometry inspection | OpenForma assets/validation.py imports OCP for STEP, units, BRep validity and bounds. geometry_bindings/cad_adapter.py uses CadQuery for digest-pinned single-body bindings. | Connect the bounded #179 importer to these contracts. Fail closed outside the supported STEP profiles. |
| Simulation | OpenForma control/package.py retains identity. control/cad_mujoco.py reads the assembly tree, STEP parts, convexity, STL, initial common volumes, transforms, limits and drives. control/readiness.py checks the installed stack. | Test conversion of actual legacy snapshots against #180 motion fixtures. Never promote a preview mesh to an exact interference check. |
| Generated models | OpenForma mechanics/solid_cad.py, gear_benchmark.py, mechanism_benchmarks.py and workspaces/projects/cad_generation.py embed OpenCAD programs. | Translate supported declarations only. Quarantine engraving, gear, hinge, flexure and project generators until explicitly migrated. |
| Distribution | [Bundle builder](../scripts/package_demo.py) and [bootstrap](../scripts/forma_bootstrap.py) request OpenForma control, CadQuery 2.8.0 and cadquery-ocp 7.9.3.1.1. [Distribution CI](../.github/workflows/distribution.yml) uses OpenForma 0.4.9 → formacad 0.2.5 → CadQuery and OCP. | Remove the bundle and installer requirements together after production consumers move. Keep the independent reader isolated. |

**Installed Rust adapter blocker.** The pinned 0.4.9 function has no
`backend` parameter. The adapter checks for it before invoking Rust.
Setting the environment variable alone cannot enable that wheel. The Rust
worker now accepts up to 128 operations.
A working three-file export cannot by itself publish a legacy version.

The P0 inventory covered 15 production files across four roles. See the [current source matches](../fixtures/cad175/dependencies.json). The adjacent EcoIR fluidics import,
four metadata or documentation matches and test/reference tooling are
reported separately. The scanner checks Git-tracked and nonignored source
and packaging files, including new files. It excludes top-level docs,
fixtures, tests, evidence and itself. Matches include comments in strings,
CLI markers, pins and recognizable binary names. It cannot trace computed
imports, opaque wheels, runtime linkage or downstream deployments. Inspect
the report's file, line and text before reviewing a fingerprint change.
The audit never rewrites its own baseline.

## Operation coverage and evidence

[Operations](../fixtures/cad175/operations.json) maps each ID to
`[classification, case ID or null, scope]`. The denominator is 34 registered
OpenCAD operations, four additional public kernel methods and 26 OpenForma
consumer contracts. The last group describes migration responsibilities,
including overlapping calls. These are not 64 independent kernel features.

| Disposition | Count | Meaning for the solid worker and native service including inspection |
| --- | ---: | --- |
| Exact | 60 | Named subset reproduced analytically, such as a centred box, Z cylinder, folded translation, ordered union/cut or editable tree replay. |
| Approximate | 2 | Tessellation and binary STL preserve a display approximation. |
| Unsupported | 2 | No equivalent contract on this route. A null probe denotes source review only. An expected rejection has a negative probe. |

General Workbench features can exist without a solid declaration translator.
Use the assembly command for joint and occurrence IDs and the solid worker
for stock geometry. The remaining gaps describe migration contracts. Related
geometry may already exist in Workbench.

[Source pins](../fixtures/cad175/sources.json) cover the
[OpenCAD registry](https://github.com/Mapped-Assembly/OpenCAD/blob/656fce271cdaff9967e80a751b7ad9332014ad70/packages/opencad/src/opencad/kernel/operations/registry.py),
public handlers, upstream consumers and original fixtures. The normalized
[cases](../fixtures/cad175/cases.json) use the box, cylinder, translation
and sphere dimensions from OpenCAD tests/kernel/test_operations.py.
[OpenForma's table](../fixtures/authoring/table.json) is reused byte for
byte on LF checkouts. The union and two plate declarations follow
[#184's solid tests](../crates/forma-core/tests/solid_asset.rs).

The worker runs in a fresh directory per case. Require a single solid,
volume within 1e−6 mm³, bounds and dimension vectors within 1e−8 mm,
and a binary STL integrated volume within 1%. Reopening the editable tree
must reproduce identical STEP bytes. A broken replacement must preserve
the prior design. Plate volumes are 72,000 − 300π − 1,280 and another
320 mm³ less after the edit. All three exports must change. The table
volume is 43,000,000 mm³. Reject a sphere, engraving on a cylinder, unequal diameters,
a leading cut and 129 operations with the expected diagnostic and empty
staging. The service probe also publishes both plate versions, verifies parent
digests and material inheritance, rejects damaged bytes, restarts, retrieves
both pins and reverts the placement. A separate branch edit from v0 must
create v2 with v0 as its parent and preserve v1.

CI uploads JSON results with source revisions, file matches, measurements,
artifact digests, negative diagnostics and remaining blockers. Changes
to the migration scope require explicit review of the operation rows,
fixture expectations, source pins and coverage lists together.

See the [P4 native and offline WASM benchmark](../fixtures/cad175/parity/README.md) for per-case tolerances, results, limits and replay commands.
