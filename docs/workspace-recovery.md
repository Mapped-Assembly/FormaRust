# Workspace recovery (#15)

The existing Rust store remains the only scene/job/publication authority. Geometry
is immutable and remains under the configured asset workspace. No new storage
format or second ledger is introduced.

## Relocation

Stop the workspace before moving it. Move the entire project, including
`.forma/` and `forma-workspace/`, together; do not move only the scene file.
Restart using the new workspace path. At service level, move both the data directory
and asset workspace and pass their new paths to the service. Manifest paths remain
relative to the asset workspace, not to the original machine or working directory.
Existing asset versions are never substituted with the newest version.

The stored workspace identity and saved scene revision survive a move; the service
session identity changes. Reconnect clients instead of replaying stale session
commands. Publication receipts and terminal job outcomes remain durable. Ordinary
layout undo history and layout command IDs remain session-local.

## Artifact recovery diagnostics

The following read-only endpoints use the existing immutable artifact verifier:

- GET `/v1/scenes/{id}/artifact-status` — checks all registered filesystem asset
  versions in a captured scene revision. Legacy unversioned references are omitted.
- GET `/v1/jobs/{id}/artifact-status` — returns the captured job and resolution of
  its exact successful result. Other lifecycle states report `not_produced`.

Python: `client.scene_artifact_status(scene_id)` and
`client.job_artifact_status(job_id)`.

Each resolved or unresolved asset entry identifies the exact version and relative
manifest path. Unresolved entries include a structured error and restoration
guidance. A missing workspace is unresolved, not a new empty store. Reports
are point-in-time observations, not persisted status or a guarantee that an external
process cannot change files later. The scene report includes the captured revision
so clients can detect stale diagnostics.

A saved scene can still be reopened with missing geometry so its identities,
poses, attachments, and version pins remain inspectable. Restore the exact bytes
under the configured root and request diagnostics again; no regeneration or
manifest rewrite is required. Artifact reads and publications retain their existing
verification gates. Successful authoring and successful historical application
are distinct from current artifact availability. Neither a cancelled nor an
interrupted job is restarted automatically.

## Verification

The existing job tests cover cancellation, duplicate retries and interruption;
publication tests cover failures before and after durable redo intent. Added
regressions cover relocation with mixed versions and attachments, missing/corrupt
geometry, recovery of an unapplied result, and preservation of the original scene
and job ledger. The native authoring test also reopens two genuinely generated
versions with an attachment. Lightweight synthetic artifact tests do not prove
CAD geometry correctness.

No automatic deletion of unreferenced versions is introduced. A result written by
a worker before its success record is durably acknowledged may remain orphaned;
an interrupted job remains explicitly interrupted rather than guessing success.
