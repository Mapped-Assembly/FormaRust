# Production CAD migration audit · #175 P0

FormaRust owns new CAD implementation. OpenCAD and OpenForma supply legacy
contracts and regression inputs. This inventory describes the path from
installed asset jobs to [native service publication](asset-publication.md#native-authoring). The packaged launcher uses [Rust exclusively](workspace-launcher.md#authoring-and-migration).

## Run from a FormaRust checkout

Use Git, Python 3.11+ and the repository Rust toolchain. Cargo needs the
locked crates in its cache for a disconnected run. The first command
builds and starts its own Rust service and needs no legacy checkout or Python CAD packages.

```sh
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
python3 scripts/audit_cad_migration.py --sources target/legacy --output target/cad175/verified.json
```

The default gate exits nonzero for inventory or fixture drift, a bad
classification, a failed positive probe or an unexpected rejection result.
`--require-retired` also fails for production dependencies or required
native contracts that still lack support. It currently exits 1 with 28
native blockers. Installed archive checks remain separate.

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
* **Publication** reopens the generated STEP and compares the solid count,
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

The audit adds inspection and assembly probes to the 13 P0 cases. Its results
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

## Decisions for the 32 remaining contracts

The [decision register](../fixtures/cad175/dispositions.json) assigns one
decision to each non-exact operation in the [capability inventory](../fixtures/cad175/operations.json).
The capability inventory still reports 32 exact, 30 unsupported and two
approximate contracts. A decision does not change measured capability.
The release policy keeps design intent, physical behavior and project
identity in scope. It retires two implementation interfaces and limits
two triangle outputs to display. A missing caller in the pinned checkout
alone is insufficient reason to retire a public operation.

### Native work in dependency order

Each of the 28 required entries has a concrete acceptance check in the
register. Some need a translator to an existing solver. Others need new
geometry. Count contracts once even where a single implementation can
satisfy several checks.

| Order | Area | Count | First integration boundary |
| --- | --- | ---: | --- |
| 3 | Physics | 5 | Preserve convexity, interference, collision and joint-frame checks before package generation. The [installed slide](workspace-launcher.md#simulate-a-published-solid) has contacts disabled. It cannot validate these contracts. |
| 4 | Editable features | 13 | Map sketches and history into [Workbench](workbench.md). Test reference rebinding and rejection beyond its current profile limits. Preserve all operations in long histories and the actual depth of engravings. |
| 5 | Additional geometry | 6 | Add analytic primitives and offset, shell and draft behavior with STEP read-back and invalid-geometry cases. |
| 6 | Generators | 4 | Translate the declarative input to the gear, hinge, flexure and hardware workflows. Verify the resulting behavior independently of the old program. |

The [pinned sources](../fixtures/cad175/sources.json) identify the registry,
handlers and consumer files. In particular, OpenForma control/cad_mujoco.py
reads the occurrence tree, compares hull and solid volumes and checks placed
intersections. Its collision mesh needs a separate validation path. The
mechanics and project generators create joints and solids, so removing the
Python execution interface leaves those design requirements in scope.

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
for the 30 unsupported contracts.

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
Setting the environment variable alone cannot enable that wheel. Also,
the worker accepts 32 operations while the legacy model permits 128.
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
| Exact | 32 | Named subset reproduced analytically, such as a centred box, Z cylinder, folded translation, ordered union/cut or editable tree replay. |
| Approximate | 2 | Tessellation and binary STL preserve a display approximation. |
| Unsupported | 30 | No equivalent contract on this route. A null probe denotes source review only. An expected rejection has a negative probe. |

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
volume is 43,000,000 mm³. Reject sphere, engraving, unequal diameters,
a leading cut and 33 operations with the expected diagnostic and empty
staging. The service probe also publishes both plate versions, verifies parent
digests and material inheritance, rejects damaged bytes, restarts, retrieves
both pins and reverts the placement. A separate branch edit from v0 must
create v2 with v0 as its parent and preserve v1.

CI uploads JSON results with source revisions, file matches, measurements,
artifact digests, negative diagnostics and remaining blockers. Changes
to the migration scope require explicit review of the operation rows,
fixture expectations, source pins and coverage lists together.

See the [P4 native and offline WASM benchmark](../fixtures/cad175/parity/README.md) for per-case tolerances, results, limits and replay commands.
