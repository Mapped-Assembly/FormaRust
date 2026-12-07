# Native scene packages

`forma.scene-package/1` is a ZIP container (`.forma.zip`) for one native scene, its exact registered filesystem asset versions, and explicitly attached manufacturing documents. It does not project a native scene through the older portable OI JSON format.

## CLI

```sh
forma-service package export scene.json ./workspace/forma-workspace factory.forma.zip ./manufacturing
forma-service package import factory.forma.zip ./restored-workspace
forma start --workspace ./restored-workspace --no-browser
```

The last export argument is optional. Without it, export includes the attachments already stored at `<asset-root>/scene-data/<hex-encoded-scene-id>/`. For an existing project, select a dedicated manufacturing directory containing the BOM, routing, layout ledger and other intended documents. Export does not sweep the entire workspace or guess which files are manufacturing records.

Import requires a **new destination directory**, validates before publishing it, and never merges into an existing workspace. Scene ID, revision, coordinates, parents, visibility, regions, colors and supported native metadata are retained. A CLI round trip preserves the original scene JSON bytes. The service exports its canonical authoritative scene serialization; formatting may differ while native scene values stay equal. Assets are copied byte-for-byte, including unused but registered versions. No latest-version lookup, geometry regeneration, source execution or ID rewriting occurs.

## Package contract

- `package.json`: schema identifier and exact inventory of each member's byte length and SHA-256.
- `scene.json`: canonical native scene contract validated by `forma-core::Scene`.
- `artifacts/assets/<asset-id>/v<version>/`: the registered manifest and all five required authored-asset files, unchanged.
- `manufacturing/<relative-path>`: opaque attached files, including nested and binary documents.

Every filesystem pin must resolve and match its scene digest, artifact inventory, dimensions and semantic metadata. Package validation reuses the service's existing authored-artifact validator. Versions 0 and 1 of the same asset are distinct entries. Unpinned imported geometry is rejected explicitly; this format does not silently flatten it or strip native fields. Empty-asset native scenes are supported.

Only the declared files are included; external machine packages, authoring job histories, undo stacks and live runtime state are not implicitly captured. Runtime binding metadata is preserved as scene data, but importing it does not start or reconnect a machine. Manufacturing documents are attached records, not executable process instructions. Unknown native schema/fields fail closed through the core validator.

## Service and OI

`GET /v1/capabilities` advertises `scene_packages.schema`, `enabled`, `import_policy: empty_workspace`, and `max_bytes`.

- `POST /v1/scenes/{id}/package`, JSON `{"expected_scene_revision": N}`, returns `application/zip`. A changed revision returns 409.
- `POST /v1/scene-packages/import`, binary ZIP body, restores and opens the scene. The response reports its original ID/revision and manufacturing-file count.

Both use existing workspace/session identity headers and loopback/origin protections. Import requires a durable store, configured asset workspace, **no loaded/saved scenes or authoring jobs**, and an absent/empty asset directory. An occupied workspace returns 409 without overwriting anything. OI's native package controls use these endpoints; offline WASM package import is not implemented. A safe standalone transfer route is CLI import followed by `forma start` against the new directory.

HTTP import stages and validates all data before installing assets and saving the scene. If saving reports an uncertain failure, assets are retained and further writes are blocked until restart/inspection; do not assume a failed request means no files were committed. An interruption between artifact installation and snapshot save can leave an unreferenced populated asset directory: use a fresh destination for retry rather than merging or overwriting it. CLI import publishes a complete staged workspace directory in a single rename.

Limits: 256 MiB compressed and total expanded payload; 32 MiB per file; 8 MiB scene; bounded inventory (up to 2047 payload files); 128 registered asset versions and 4096 instances/regions. Portable paths use ASCII, forward slashes, no absolute/traversal/control/Windows-invalid components. Duplicate and case-colliding paths, symlinks, special files, ZIP64/multi-disk archives, undeclared files and mismatched hashes are rejected. Hashes detect corruption; they are not publisher signatures.

## Validation

`tests/test_scene_package.py` runs the actual CLI and TCP service. It covers two pinned versions of one asset, parent transforms, region geometry, visibility, colors, revision preservation, nested manufacturing documents, byte-identical CLI re-export, service restart, identity/revision conflicts, occupied destinations and malformed/tampered archives.

Additional local integration used an existing private manufacturing workspace through the real OI upload → fresh service → viewport → download flow: 58 instances, 9 regions, 28 pinned asset versions, 168 artifact files and 7 manufacturing files were preserved, with no browser page errors. Private CAD and manufacturing documents are not repository fixtures.
