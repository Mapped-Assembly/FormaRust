# Semantic dependencies and runtime policy (#12)

Asset publication now reconciles declared references under the same scene/job lock and redo transaction used by #11. The service never chooses a face by mesh index, matching name alone, or proximity. It accepts compatible, digest-bound author mapping evidence; otherwise it reports unresolved consumers and leaves the scene, version pins, attachments, and runtime bindings unchanged.

## Snapshot and author contract

Snapshots with semantic inventories or bindings use **0.3.0**. The optional `assets[].semantics` is copied from the verified manifest's `semantics` field. Both the old and new artifact manifests and their file inventories are verified before replacement, and stored old metadata must equal the verified old manifest. This prevents edited snapshot metadata from substituting for source evidence. Legacy 0.1.0/0.2.0 snapshots keep their original representation until a semantic asset or binding is introduced.

An authoring integration may include this object inside `forma.authored-asset/1` before computing its final manifest digest:

```json
{
  "schema_id": "forma.semantics/1",
  "frame_id": "table-design-origin",
  "local_frame": {"translation_m": [0, 0, 0], "rotation_xyz_deg": [0, 0, 0]},
  "references": [
    {"id": "tabletop.top.v1", "kind": "surface", "frame": {"translation_m": [0, 0.75, 0], "rotation_xyz_deg": [0, 0, 0]}}
  ],
  "mapping": {
    "base": {"asset_id": "TABLE_ASSET_ID", "version": 0},
    "source_digest": "sha256:EXACT_BASE_MANIFEST_DIGEST",
    "mappings": [
      {"source_id": "tabletop.top", "targets": ["tabletop.top.v1"], "evidence": "Author confirmed the same named top plane; width extended with unchanged reference frame"}
    ]
  }
}
```

Semantic transforms are **asset-local Y-up meters**, unlike raw STEP coordinates. `local_frame` identifies the asset origin/basis relative to the author's stable design frame; reference frames are relative to that asset frame. The normal instance transform remains independent. Origin/basis identity or transform changes are rejected, including cases without attachments. Reference-frame changes are also rejected for bound consumers; this implementation does not silently compensate or reposition them.

`mapping: null` is valid for a generated base. Mapping evidence must name the exact old asset ID, filesystem version, and manifest digest. Zero targets explicitly means removal; two or more targets are ambiguous. One target is accepted only when both reference kinds and complete reference frames match. Duplicate reference IDs, duplicate mapping sources/targets, missing targets, malformed frames, and unsupported semantic schemas are invalid.

The authoring integration is responsible for truthful geometry-to-semantic associations and evidence. Rust validates the contract and exact artifact binding; it does not prove CAD topology correspondence from text or run a second geometry kernel. **The current pinned OpenForma preview does not automatically emit this optional semantic inventory.** Such unannotated artifacts retain #11's conservative attachment policy: declared semantic attachments cannot be fabricated, and existing child attachments block replacement. Legacy unannotated versions still use the fixed STEP coordinate contract; adding/removing explicit frame metadata during replacement is rejected. This issue adds the safe integration boundary, not automatic topology naming in OpenForma.

## Declare consumers

Use the revision-checked command endpoint (or `client.command`) with `operation: set_dependency`:

```json
{
  "operation": "set_dependency",
  "dependency": {
    "id": "table-zone-binding", "entity_id": "zone", "instance_id": "table",
    "kind": "work_zone", "reference_id": "tabletop.top"
  }
}
```

The supported consumer kinds are `selection`, `work_zone`, `camera`, `mount`, `collision`, `joint`, `support`, and `runtime`. The affected entity must exist. Work-zone owners must be child regions; camera/mount owners must be child instances. Selections and attachments require a named reference in the currently pinned asset. Whole-body runtime bindings may use `reference_id: null`.

`set_dependency` explicitly creates or rebinds selections/attachments. `remove_dependency` with `dependency_id` explicitly removes those bindings; neither command guesses a replacement surface. Both use ordinary expected revision, retry identity, and layout undo/redo rules. Removing a binding does not remove its child entity: an undeclared child still blocks publication until it has a valid binding. Persist layout/binding edits with the existing save command; publication checkpoints them automatically.

Compatible publication updates only reference IDs targeting the selected instance. Entity placement, parent relationships, attachment offsets, visibility, and unrelated instances/bindings stay unchanged. The dependency changes participate in the same crash-recoverable publication commit and receipt as the asset version pin.

## Unresolved reports

Publication and publication-check failures expose `error.details.unresolved`. Each item includes `dependency_id` when declared, `entity_id`, `instance_id`, a stable `reason`, and `remediation`. Python `ServiceError.details` preserves the report. Failed application of an authored job also persists the report in `job.state.application.error.details`, so diagnostics survive restart. Preflight is read-only.

Reasons include `UNDECLARED_ATTACHMENT`, `MAPPING_REQUIRED`, `REFERENCE_REMOVED`, `REFERENCE_AMBIGUOUS`, `REFERENCE_FRAME_CHANGED`, `ASSET_FRAME_CHANGED`, and `RUNTIME_ADAPTER_REQUIRED`. No partial mapping commits when any selected consumer is unresolved. Explicit reverse evidence is required for an attached revert; an old version is not assumed compatible merely because it was previously used.

## Runtime boundary

**No runtime refresh adapter is installed.** Every declared collision, joint, support, or runtime binding blocks replacement, as does the existing cloud geometry binding. The service does not pretend to rebuild physics, invalidate an external body, or resume a simulation. An external integration must register its bindings before relying on them; the service cannot discover unregistered external state.

Runtime bindings cannot be removed, changed into selections, or erased through undo by this API. Detachment/refresh through a runtime owner requires a future supported adapter; restarting the service does not detach persisted bindings. Scene-level simulation gating remains in force. This is the explicitly blocked path permitted by #12, rather than an implementation of live physics refresh.

## Tests

`tests/test_dependencies.py` exercises real HTTP publication with synthetic author-supplied semantic manifests: compatible width edits with a zone/camera/selection, removed and ambiguous faces, origin and reference-frame changes, wrong-base evidence, missing references, each runtime binding kind, undo/removal bypass rejection, unchanged unselected bindings, explicit revision-checked removal, and crash recovery of reconciled bindings. These fixtures test the integration contract, not automatic CAD semantic discovery. The existing installed OpenForma/OCCT suite separately continues to test real geometry generation and publication.
