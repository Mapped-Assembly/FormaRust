# Asset jobs — protocol version 1

Manual UI controls and agents use the same job API. Rust owns the lifecycle and immutable submission identity. The job ledger contains intended scene/instance references, not another scene snapshot. OpenForma authoring is connected by the [installed adapter](openforma-adapter.md); scene publication is connected in #11.

**Default capability:** the service accepts, persists, polls and cancels jobs without an executor. Supply `--data-dir` and `--asset-workspace` for [Rust-native authoring](asset-publication.md#native-authoring). Add `--openforma-python` only to select the [installed OpenForma adapter](openforma-adapter.md). Without those worker options, `GET /v1/capabilities` reports `asset_jobs.executor_available: false`. Accepted jobs remain queued until an executor is connected; acceptance never claims generated geometry or a scene edit. The Rust lifecycle exposes start/progress/succeed/fail for both executors; browser/native clients cannot forge worker completion through HTTP.

## Submission contract

```json
{
  "job_version": "1",
  "job_id": "table-generation-001",
  "scene_id": "room-table",
  "expected_scene_revision": 0,
  "scope": {"kind": "insert", "instance_id": "new-table"},
  "request": {
    "operation": "generate",
    "input": {
      "kind": "declarative",
      "specification": {"type": "table", "width_m": 2}
    }
  }
}
```

`input` is either a non-empty declarative JSON object or `{"kind":"prompt","text":"Make a table"}`. The example specification illustrates the envelope; it does not declare a working OpenForma schema. The adapter must validate its supported specification schemas, geometry dependencies and source availability before dispatching actual authoring.

For editing, replace `scope` and `request`:

```json
{
  "scope": {"kind": "replace", "instance_ids": ["table-01"]},
  "request": {
    "operation": "edit",
    "base": {"asset_id": "table-asset", "version": 0},
    "input": {"kind": "prompt", "text": "Make the tabletop 20 cm wider"}
  }
}
```

`version` is the exact immutable vN integer. Omitted versions, `latest`, unknown fields, unknown operations/input kinds, empty inputs, incompatible scopes and duplicate target IDs are rejected before queueing. Generation currently supports insert scope; editing supports explicit replace scope. No implicit replacement of every instance sharing an asset. The publisher validates actual scene existence, instance membership, base compatibility and expected revision at application time; queue admission alone does not validate or reserve a scene.

Bounds: 64 KiB per request; 256 retained jobs per ledger; 128 explicit replacement targets; IDs 1–100 UTF-8 bytes. No terminal ID eviction or automatic pruning. Ledger storage is bounded to 20 MiB. Extend/archive this explicitly before production-scale use rather than allowing retry IDs to be forgotten.

## HTTP and Python

| Endpoint | Request | Response |
|---|---|---|
| POST `/v1/jobs` | JobRequest above | `{"job": {"request": ..., "state": ...}}` |
| GET `/v1/jobs/{job_id}` | None | Same job snapshot |
| POST `/v1/jobs/{job_id}/cancel` | `{}` | Same snapshot with terminal cancellation when allowed |

All use protocol-v1 service error envelopes and the existing loopback Host/Origin guards. Typical codes: `JOB_VERSION`, `JOB_INVALID` (422), `JOB_ID_REUSED`, `JOB_TRANSITION`, `JOB_LIMIT` (409), `JOB_NOT_FOUND` (404), `JOB_STORAGE`, `JOB_RECOVERY_REQUIRED` (503). Invalid JSON/unsupported enum shapes use the service's existing `JSON` error.

```python
from forma_client import Client

client = Client("http://127.0.0.1:8001")
payload = {
    "job_version": "1", "job_id": "my-table-job", "scene_id": "room-table",
    "expected_scene_revision": 0,
    "scope": {"kind": "insert", "instance_id": "new-table"},
    "request": {"operation": "generate", "input": {"kind": "prompt", "text": "Make a table"}},
}
job = client.submit_job(payload)
assert client.submit_job(payload) == job  # same ID/payload never queues twice
print(client.job("my-table-job"))
print(client.cancel_job("my-table-job"))
```

No client-specific mutation path exists. HTTP does not expose start, progress, failure, completion or application-record endpoints; those are trusted adapter/publisher operations in Rust.

## State and concurrency rules

- `queued → running → succeeded | failed`; `queued | running → cancelled`.
- Running progress starts at 0 and is monotonic through 99. Successful completion supplies a result instead of a running percentage.
- `succeeded` means **authoring finished**, not “scene updated.” Its result has `asset: {asset_id, version}`, a workspace-relative `manifest_path`, and a non-empty `source_digest`. The adapter must verify the actual file/digest; the lifecycle only validates the reference contract. Edit results must retain the asset ID and advance the base version.
- Successful jobs carry a separate application status: `pending`, `blocked` with a structured error, or `applied` with the committed scene revision. The publisher records application only after the authoritative scene command succeeds. `applied` is immutable. A conflict retains the authored output for explicit resolution; it does not trigger generation again.
- Identical job ID/payload retries return the existing job in any state. Changed payloads are rejected. Failed/cancelled jobs are never requeued by resubmission; a deliberate new attempt requires a new ID. Identical successful completion/failure callbacks are idempotent; changed or late callbacks are rejected.
- Mutations are serialized. If cancellation wins first, completion/progress cannot add a result or apply anything. If completion wins first, cancellation fails with `JOB_TRANSITION`. Cancelling is a logical fence, not a guarantee an external CAD process has stopped or that staged files have been deleted. The adapter must stop work where possible and leave late output unreferenced; it must never publish on behalf of a cancelled job.

## Durability and executor integration

With `--data-dir`, all admitted jobs and cancellation transitions are written automatically to `jobs.json` using atomic replacement and the same exclusive data-directory lock as scene persistence. Scene **Save** is not required to save job lifecycle changes. Without `--data-dir`, `asset_jobs.durable` is false and jobs are session-only.

The service mutates a candidate ledger, persists it, then installs/acknowledges it. A failed write quarantines job reads and mutations until restart, including failures where rename may have succeeded but directory fsync did not. This prevents an uncertain disk state from being overwritten using stale memory. The previous scene remains independent and usable.

Recovery validates the entire ledger before readiness. Queued jobs remain queued; completed results and blocked/applied outcomes remain intact; failed/cancelled jobs remain terminal. Previously running jobs become failed with `INTERRUPTED`, and that recovery decision is persisted before serving. Corruption/unsupported ledger versions abort startup rather than clearing history. There is no blind retry of interrupted or completed generation. Inspect output artifacts before issuing a new job after interruption.

The installed executor uses the same serialized, persist-before-acknowledgment transaction boundary for start/progress/succeed/fail. Persist `running` **before** calling the external generator and persist the result before exposing it to publication. Never hold the job lock while authoring; reacquire and recheck cancellation for callbacks. #11 owns atomic scene application and reconciliation of the scene-commit/job-record crash window; this job ledger does not pretend to provide a distributed transaction or prove scene commit by itself. #15 extends recovery to generated asset files and the complete workspace.

## Validation

`cargo test --workspace --locked` covers contract round trips, pinned edits, invalid inputs, progress, every lifecycle terminal state, callback retries, cancellation ordering/concurrent races, application conflicts, corrupt ledgers and recovery without rerunning.

`python -m unittest discover -s tests -v` uses the real service and installed client to cover shared manual/agent semantics, conflicting submissions, durable retries/cancellation, recovery of persisted executor outcomes, failed-write quarantine, corrupt startup and explicit in-memory mode. Executor outcomes seeded for recovery tests are fixtures, not claims of actual OpenForma generation. Real authoring adapter tests are documented in [the installed adapter guide](openforma-adapter.md).
