# Asset publication (Epic 2.3 / #11)

The authoring job produces immutable files. A separate, explicit publication binds that result into a Rust scene and advances its revision. Start the native service with a durable scene directory and a private asset workspace.

```sh
cargo build --locked -p forma-service
target/debug/forma-service serve --data-dir ./data --asset-workspace ./workspace
```

## Native authoring

Submit [asset jobs](asset-jobs.md) using the [solid declaration](forma-solid.md). The service runs its own executable in a child process with timeout and cancellation. It needs no Python interpreter, separate worker on PATH or CAD installation. Passing `--openforma-python` explicitly selects the [legacy adapter](openforma-adapter.md) for that service. The [packaged launcher](workspace-launcher.md#authoring-backend) passes this option only with `FORMA_WORKSPACE_AUTHORING=legacy`.

Generation creates a UUID and v0. An edit supplies a complete replacement specification and an exact base pin from the scene or a previous successful job in that scene. The worker verifies the pinned manifest and artifacts before using the base. An optional `material` string (1–128 bytes, no controls or blank labels) is inherited when omitted on edit. This is a material label on the declaration, tree nodes and manifest. It makes no physical property claim.

Native manifests use `forma.authored-asset/2` with four hashed files, `specification.json`, `model.step`, `model.stl` and `model.tree.json`. The manifest records the base identity and digest, job, scene, expected revision, kernel version, coordinates and analytic measurements. Legacy v1 manifests retain their five-file contract including `model.py`. The verifier never executes it.

The child replays the feature tree and compares STEP bytes, writes and syncs files in private staging and verifies the inventory. The parent rechecks job state under the job lock and renames the complete directory to `assets/<id>/vN`. An edit of an older pin takes the next unused number above all existing versions and keeps its actual parent. A version collision fails without replacing an accepted directory. A crash before journal acknowledgement may leave unreferenced staging or a complete, unregistered version. Never infer an active pin from directory order. Use one service writer per workspace.

Run the [plate regression](../tests/test_native_authoring.py) after building the service.

```sh
PYTHONPATH=python python3 -m unittest discover -s tests -p test_native_authoring.py -v
```

## Contract and migration

Legacy `0.1.0` snapshots remain readable and keep their original serialization. Their missing filesystem versions remain unknown; they are never relabeled v0. First publication explicitly upgrades the snapshot to `0.2.0`. Assets are keyed by `(id, filesystem_version)` and instances pin `(asset_id, asset_version)`. Old unversioned references can coexist with authored references. Asset identity, manifest `source_digest`, optional `project_revision`, filesystem version and optional `cloud_version_id` remain separate fields. Versioned assets include their workspace-relative `manifest_path`.

The geometry manifest fixes source coordinates to millimeters, right handed, Z up. Scene coordinates remain meters, right handed, Y up: source points map to `[x, z, -y] / 1000`, and dimensions to `[x, z, y] / 1000`. No implicit centering or normalization occurs. Clients must understand snapshot 0.2.0 before displaying these references. Existing OI 0.1.0 rendering support is not upgraded by this issue.

## Insert, replace and revert

`POST /v1/scenes/{id}/publications` accepts this strict request (use the actual result asset ID):

```json
{
  "command_id": "publish-generated-table",
  "expected_scene_revision": 0,
  "source": {"kind": "job", "job_id": "generate-table"},
  "placement": {
    "kind": "insert",
    "instance": {
      "id": "table", "name": "Table", "asset_id": "ASSET_ID", "asset_version": 0,
      "cloud_version_id": null, "parent_id": null,
      "transform": {"translation_m": [2, 0, 1], "rotation_xyz_deg": [0, 30, 0]},
      "visible": true
    }
  }
}
```

Use `client.publish(scene_id, request)` or `client.check_publication(scene_id, request)`. The latter calls `POST /publication-check` and verifies the same candidate without modifying scene, job status, or receipts. Neither method reruns authoring. The check is advisory; actual publication repeats all checks under the scene/job locks.

For a completed edit job, change placement to:

```json
{
  "kind": "replace",
  "instance_ids": ["table"],
  "base": {"asset_id": "ASSET_ID", "version": 0}
}
```

The selected IDs and base must match the authoring job's declared scope. Each selected instance must still have that exact base pin. The entire group succeeds or fails together. Replacement preserves IDs, names, parents, visibility and placement; unselected instances keep their previous pins.

To insert another instance of an already registered version, use source `{"kind":"registered","asset":{"asset_id":"ASSET_ID","version":0}}` and a new insertion ID. To revert, use that registered source with replacement placement whose `base` is the current version. This creates a new scene revision and preserves every registered version and file.

A successful publication is a layout undo/redo history barrier. Use an explicit registered-version publication to revert an asset change; it rechecks bytes and dependencies. Subsequent layout edits still support normal undo/redo. Previous layout command IDs stay reserved in the current session; publication receipts remain reserved across restarts.

## Validation and dependency policy

Publication verifies result/manifest identity, safe workspace-relative paths, absence of symlinks below the configured root, manifest SHA-256, the schema-specific file inventory, file lengths and SHA-256, supported STEP header and binary STL structure with finite components, positive dimensions/volume, and supported schema/frame/geometry filenames. Limits are 1 MiB per manifest and 32 MiB per artifact. The native author validates sectional solids during generation. An independent STEP import remains a separate check. Artifacts must remain immutable; verification is not a guarantee against an external process changing files after commit.

`forma_core::publication::prepare` requires an explicit precommit callback. The service always invokes `check_dependencies`. [Semantic dependency reconciliation](dependency-reconciliation.md) permits explicitly mapped, frame-compatible attachments and selections; undeclared children and runtime/cloud bindings block replacement. The editor lifecycle gate must permit edits. The current service has no external runtime refresh adapter and explicitly blocks live-bound replacement. There is no automatic replacement on authoring completion and no bypass flag in the HTTP request.

Missing/corrupt artifacts, unsupported formats, identity/scope errors, stale revisions, and blocked dependencies leave the scene unchanged. A successful author's result stays available; validation/revision/dependency failures record `application: blocked`. After resolving the cause, explicitly submit a new attempt with the current scene revision (and a new command ID if desired). Successful application records `application: applied` with its committed scene revision. An applied job cannot be published again under a different command ID.

## Retry and crash recovery

An identical successful `(scene_id, command_id, request)` returns its original receipt even after later revisions, reverts, or restart. Reusing that ID for a different payload is rejected. Receipts are checked before rereading artifacts so a committed request remains retryable even if external files subsequently disappear. The ledger retains at most 4096 publication receipts and never evicts a retry identity.

Under scene-then-job locks, the service validates candidates, durably writes a redo intent, checkpoints scene/job ledger/receipt ledger, removes the intent, and only then exposes the committed state. A failed/uncertain write quarantines requests and worker mutations until restart. Startup replays a complete outstanding intent before job recovery and readiness. Corrupt intent aborts startup. Reopen the saved scene with `client.open_saved(scene_id)` after restart; loading a different snapshot under a published scene ID is rejected.

Publication automatically checkpoints the entire current scene, including preceding unsaved layout edits. Filesystem durability uses the existing single-owner Linux atomic-rename/fsync store. Artifact files are not copied into the store or deleted on revert; keep the configured workspace available. This is not cross-host or distributed storage.

## Verification

`cargo test --workspace --locked` covers migration, multiple pins, atomic selected-group replacement, immutable registered metadata and an injected dependency veto. HTTP tests cover insertion retries, selected-instance replacement preserving poses, conflict/reapply without regeneration, explicit revert, missing/corrupt/unsupported artifacts, invalid identity, dependency blocks, durable receipts and failures before/after redo intent.

The opt-in installed OpenForma test generates real STEP/STL geometry, publishes v0, inserts a second v0 instance, edits the tabletop from 1200 to 1600 mm, and publishes v1 only to the selected instance. Enable with `FORMA_OPENFORMA_PYTHON` as described in the adapter guide. The synthetic artifact fixtures in lightweight publication tests exercise protocol/format validation, not native CAD correctness.

## Verified OI artifact reads (#13)

The companion OI authoring UI consumes snapshots 0.1.0–0.3.0 and fetches exact registered assets through:

- `GET /v1/scenes/{scene}/assets/{asset}/versions/{version}/preview` — verified binary STL, application/octet-stream.
- `GET /v1/scenes/{scene}/assets/{asset}/versions/{version}/specification` — verified source declaration, application/json.
- `GET /v1/scenes/{scene}/assets/{asset}/versions/{version}/step` — verified STEP, application/octet-stream.
- `GET /v1/scenes/{scene}/assets/{asset}/versions/{version}/tree` — verified feature tree, application/json.

Only a scene's registered version may be read. All four endpoints validate the manifest and full artifact inventory and return the same bytes whose hash was verified, with no second unchecked read. Unknown versions/kinds and altered/missing files fail. The existing Host, Origin, no-store and recovery gates apply, and responses include nosniff. No arbitrary workspace files are exposed. Global capabilities advertise `asset_artifacts.registered_versions` and supported formats.

The installed adapter workflow pins an OI consumer commit and runs its real browser acceptance tests against the service under test. That path uses the installed native OpenForma author, actual scene publications, and real geometry fetches. Screenshot evidence is uploaded by CI. Launcher/distribution work remains #14/#16.

See [workspace recovery](workspace-recovery.md) for exact-version resolution diagnostics and relocating an intact workspace (#15).
