# Contract mapping and compatibility

This is the bootstrap for issue #2. Native fields are required unless typed as
Option; unknown native fields and unsupported schema versions are errors.
`Scene::from_json`, `Scene::to_json` and `oi::import` are validated boundaries.
Raw Serde decoding and construction of public structs do not imply validation;
consumers must call `validate` before using constructed/mutated values.

## Sources inspected

- OpenIndustries commit `03c835ea0e5537bc172e2603431b5b0b802d7281`:
  `src/lib/workspace.ts`, `src/lib/scene.ts`, `src/lib/form.ts`,
  `packages/space-ir/src/index.ts`.
- OpenForma commit `562c6578aa7fbfa18cb8009c0a4363152c6c2e1b`:
  mechanical placement conventions in `forma_core/agents/orchestrator.py`.
  The OI Form importer supplies the concrete mm/Z-up conversion.

## Mapping

| Existing field/concept | Rust contract |
| --- | --- |
| OI `format: astra.scene`, `version: 1` | Explicit OI adapter; native snapshot version `0.1.0` |
| OI `units: m`, `upAxis: Y` | Metric right-handed Y-up coordinates |
| OI `room` | Width/depth/height, **not** XYZ extents |
| OI asset `dimensions` | XYZ extents (zero allowed for planar geometry) |
| OI `assets[].id`, `source.digest` | Asset ID plus exact source digest |
| OI `projectRevision` | Optional project revision, never synthesized |
| OI instance `cloudVersionId` | Independent exact cloud version |
| OI instance `position`, `rotation` | Parent-relative meters and intrinsic XYZ Euler degrees; imported instances have scene parent |
| SpaceIR region `parent_id` | Shared parent-reference concept; native MVP regions may also attach to instances |
| SpaceIR world `axes: XZ` | Native rectangular regions lie on local XZ plane |
| SpaceIR polygon, frame/evidence/topology | Not imported or reimplemented in this slice |
| UI selected instance/region | Typed selection target, outside scene state and revisions |

The native snapshot is an editing envelope around existing source concepts, not a
replacement for SpaceIR, HardwareIR, geometry schemas or ProcessIR. A full SpaceIR
adapter requires preserving frame calibration, polygons, unknown geometry and
evidence. This slice rejects SpaceIR input rather than approximating it as rectangles.

## Geometry and coordinates

Transform translation is XYZ meters relative to the parent. Rotation is the same
intrinsic XYZ Euler convention used by OI/Three.js, with no scale.
Region origin is its center; size is `[width_x, depth_z]`. Regions are planning
areas, not physical surfaces, walls, or collision shapes. Parent graph validation
permits instance/region parents and rejects missing references and cycles. Computing
world points and region corners is provided by `Scene::world_point` and
`Scene::region_world_corners`. Containment/support validity and geometry edits
remain later work; frame resolution does not establish physical validity.

OpenForma mechanical points convert by
`[x_mm, y_mm, z_mm] -> [x/1000, z/1000, -y/1000]`.
This is a right-handed basis rotation, not an axis-label swap. The inverse is
`[x_m, y_m, z_m] -> [1000*x, -1000*z, 1000*y]`.
Do not apply it again to already imported OI vertices.
Do not apply the point helper to Euler angles: rotation conversion would require
basis conjugation. OI imported rotations are already in the target frame.
OI also normalizes asset origins; the point helper alone does not reproduce that
asset-import operation.

## Preservation and unsupported behavior

The complete original OI JSON value is retained in `source_oi`, including bundled
geometry, inspection metadata, source project IDs and unknown extensions. The
round trip preserves JSON values, not whitespace or source key order. This archive
does not participate in mutable transform ownership. Consumers must use the typed
current snapshot for placements, not replay stale source transforms.

The importer validates the supported static scene envelope, identities and
transforms. Bundled CAD meshes and opaque metadata are **not** verified, executed,
downloaded or guaranteed renderable by Rust. Their eventual consumer must validate
them with its native validator. Unknown source fields are retained, never treated
as supported capabilities. Unknown native fields are rejected to avoid accidental
loss across editing snapshots.

Rust validates authored timelines on import and on each `set_animation` command.
OI samples these visual tracks for playback and export. Machine execution is independent.
The `replace_oi` command commits a complete flat portable document with revision checks
and undo history. It rejects replacement of native hierarchy, regions, semantics, versioned assets and dependencies.

IDs are stable strings, not array offsets. Assets have their own ID namespace;
instances and regions share a scene entity namespace. Source digests, project
revisions and cloud versions remain distinct. No `v0` is invented for unversioned
sources. Selection resolves targets but does not mutate revisions.

## Version evolution

`0.1.0` is an explicit bootstrap format, not a promise of permanent compatibility.
A changed format requires a new version plus an explicit migration or rejection.
Source format versions remain independent. Future changes must run these fixtures
and rejection tests. Generated language bindings, surface topology references and
schema publication are deferred until the consumer protocol is built.
