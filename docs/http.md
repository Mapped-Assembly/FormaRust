# Local HTTP service — protocol v1

Start with `cargo run --locked -p forma-service -- serve --port 0`.
The default port is zero: the OS allocates an available port. Bind address is always
127.0.0.1. A requested occupied port fails with instructions to use zero; the server
does not terminate other processes. A flushed stdout JSON readiness line reports
the endpoint after binding and constructing the router. Ctrl-C initiates shutdown.

Add repeated `--allow-origin http://localhost:5173` options for browser consumers.
Only exact local origins are accepted; no wildcards, credentials, paths or `null`.
Requests with an unapproved Origin are rejected before routing, including writes.
Preflights permit GET/POST and Content-Type. Host is restricted to localhost or
127.0.0.1 with the selected port. Native clients without Origin are permitted.
This is a trusted local development service, not a remotely authenticated service.
Do not expose it through a public proxy. Browser credentialed requests are not enabled.

## Endpoints

| Method/path | Request | Response |
| --- | --- | --- |
| GET `/health` | None | Readiness, protocol/schema versions, `durable` (true when `--data-dir` is set) |
| GET `/v1/capabilities` | None | Supported operations, frames, input formats and limits |
| POST `/v1/scenes` | Load envelope below | `{"scene": snapshot}` |
| GET `/v1/scenes/{id}` | None | `{"scene": current_snapshot}` |
| GET `/v1/scenes/{id}/capabilities` | None | Editor capabilities and current scene revision |
| POST `/v1/scenes/{id}/commands` | Full command from [editing.md](editing.md) | Original receipt plus current scene revision |

All POST requests require Content-Type application/json. URL-encode scene IDs as
one path segment. Undo/redo use the command endpoint, preserving command IDs and
expected revisions; there is no alternate unvalidated history endpoint.

Load an OI document with:

```json
{"format":"oi","scene_id":"room-table","document":{"format":"astra.scene","version":1}}
```

The `document` above is abbreviated: supply the complete fixture or actual OI
manifest. Native snapshots use `{"format":"native","document":snapshot}`.
The snapshot's ID is its scene ID. Loading is create-only: an existing ID returns
SCENE_EXISTS even for identical input. If a load response is lost, GET that ID and
compare the snapshot; loading never resets edits, history or successful-command IDs.

One Editor is retained per scene, and all requests share a serialized critical
section. Two writers using the same expected revision cannot both commit. Command
responses contain `receipt.scene_revision` (original commit revision) and
`scene_revision` (current head at response construction); retries may differ.
Poll GET for the authoritative snapshot. No Python/TypeScript edit engine exists.

## Errors and limits

Errors have `{ "error": {"code", "path", "message"}, "scene_revision": number_or_null }`.
Revision conflicts include the current head so clients can refresh before deciding
whether to resubmit. A successful command ID cannot be reused for a changed payload.

| HTTP status | Typical errors |
| --- | --- |
| 400 / 415 | Malformed JSON / wrong Content-Type (`JSON`) |
| 403 | Disallowed `ORIGIN`, `HOST`, or `PREFLIGHT` |
| 404 / 405 | `SCENE_NOT_FOUND`, `NOT_FOUND`, `METHOD` |
| 409 | `REVISION_CONFLICT`, `COMMAND_ID_REUSED`, `SCENE_EXISTS`, empty undo/redo, session limits |
| 413 | `BODY_LIMIT` |
| 422 | Invalid JSON shape, schema, references, dimensions or `ENTITY_LIMIT` |

Service bounds: 8 MiB request body; 16 loaded scenes; 4,096 instances+regions and 128
assets per scene; 512 successful commands per scene session. Failed commands do
not consume the command quota. Exact successful retries remain available at the
quota. Limits are reported by capabilities. No scene deletion/reset endpoint is
provided; save snapshots before restarting at a limit.

State, history and receipts are in memory. With `--data-dir`, explicit revision-checked saves persist the native scene. Reopen starts a fresh history/receipt session. See [persistence endpoints and installed demo](installed-demo.md).
Reopening a native snapshot retains revision but starts fresh receipt/history state.
The service does not attach active simulations or expose a way to declare them
safe to edit. Physical runtime integration remains unsupported.

## Python

Install with `python -m pip install ./python` (Python 3.10+). The package has no
runtime dependencies beyond the standard library and contains typing information.
It is packaged in the repository; it has not been published to PyPI.

```python
import json
from pathlib import Path
from forma_client import Client, ServiceError, new_command_id

client = Client("http://127.0.0.1:PORT")  # Replace PORT with the reported number.
scene = client.load_oi("table-demo", json.loads(Path("fixtures/room-table.oi.json").read_text()))
command_id = new_command_id()  # Retain this ID and payload for retries.
result = client.move("table-demo", "table-01", scene["revision"],
                     (3.0, 0.0, 1.0), (0.0, 30.0, 0.0), command_id=command_id)
print(result, client.snapshot("table-demo")["revision"])
```

`Client.command` supports region operations; `submit` accepts the exact command
object for replay. `undo` and `redo` use that same interface. ServiceError retains
HTTP status, error code, path and current revision. Transport failures use
UNAVAILABLE. A timeout does not prove a write failed: retry the exact command ID
and payload. The client never silently retries a mutation or invents a revision.

Run real process/TCP tests with:

```bash
cargo build --locked -p forma-service
python -m pip install ./python
python -m unittest discover -s tests -v
```

Tests launch and stop their own ephemeral-port service and use installed client
code in CI. They do not depend on an already running server or browser.


## Asset jobs

`POST /v1/jobs`, `GET /v1/jobs/{id}` and `POST /v1/jobs/{id}/cancel` expose the shared [asset-job contract](asset-jobs.md). Global capabilities report job version, limits, durability and executor availability. Job acceptance never changes a scene.


## Required workspace/session preconditions

Before using this service, GET `/health` and verify `identity.version == "1"`.
Its `identity.workspace_id` is a UUID persisted in `--data-dir/workspace-id`;
`identity.session_id` is a fresh UUID for each service start. Without a data
 directory the workspace ID is ephemeral too. Existing data directories receive
an ID under their exclusive lock; malformed/unreadable identity files abort startup.
An intact copied workspace retains its identity but receives a new session ID.

Every POST must send `X-Forma-Workspace` and `X-Forma-Session` with the captured
values. Identity-aware GET requests send them too. Missing/partial headers return
409 IDENTITY_REQUIRED; mismatches return 409 IDENTITY_MISMATCH before mutation.
CORS permits these headers and exposes errors to allowed origins. IDs are concurrency
preconditions, not credentials or an authorization boundary. Unguarded reads remain
available for discovery and artifact downloads.

Python Client and OI RustClient automatically negotiate once and retain the identity.
They never rebind on polling, retry, health refresh or transport recovery. Create a
new client (OI: explicitly Connect/Open saved scene) after reviewing the restart;
reload the authoritative snapshot and formulate a new command. Do not replay an old
uncertain command automatically. Both constructors accept an optional expected
workspace ID to reject connecting to the wrong workspace on the first handshake.

This is an intentional compatibility change: old write clients are rejected.
Deploy the matching Python client and OI identity adapter with this service. The
scene/command schema remains unchanged. Update raw HTTP callers and scripts to
capture identity and send both headers; do not add a legacy-write bypass.

## Trusted virtual-runtime detach

With a private 32+ character `FORMA_RUNTIME_ADAPTER_TOKEN`, the service accepts
`POST /v1/scenes/{id}/runtime-detach` from its configured OpenForma control host.
Existing workspace/session headers and `X-Forma-Runtime-Adapter` are required;
any browser Origin is rejected. Body fields are `expected_scene_revision`,
`dependency_id`, `instance_id`, `asset_id`, `asset_version`, and
`runtime_owner: {machine_id, epoch}`. That owner must exactly match the persisted
whole-instance runtime dependency. This is a privileged adapter contract: the
trusted host must retire execution before requesting removal.

Success increments the revision, atomically saves the scene and establishes an
undo/redo barrier. A disk-write failure requires service recovery; the in-memory
editor never exposes uncommitted removal. Generic commands still cannot remove or
overwrite runtime guards. Legacy dependencies without owner metadata are rejected.
Runtime motion never writes scene revisions. The shared token identifies one
trusted host per Rust service; it must never be exposed in browser configuration.

### Articulated guard groups

`set_dependencies` registers a nonempty set of uniquely identified dependency declarations
atomically in one revision. Full scene validation and runtime-guard immutability
apply to the whole candidate; invalid siblings cannot leave partial guards.

The trusted runtime-detach request optionally includes `additional_bindings`,
a list of `{dependency_id, instance_id, asset_id, asset_version}` pins sharing
the primary `runtime_owner`. The primary and additional pins must include every
guard for that machine/epoch in this scene, with unique guards and instances
without a separate body-count limit. Request byte limits still apply. All exact pins are validated before one durable
removal/history barrier. Omitting or changing one sibling rejects the whole group.

Repeated warehouse instances share immutable asset versions. Global capabilities advertise `max_entities` and `max_assets` separately; viewers must not substitute a smaller editor-specific entity limit.

### Asset colors

Native scene asset references accept optional `color_rgb: [r, g, b]` in linear RGB,
with finite channels between 0 and 1. For example, `[0.7, 0.15, 0.03]` gives a brown-orange
asset. Omitted colors leave uncolored geometry white; existing imported part colors
are preserved unless the scene supplies an override. The scene owns this appearance,
separate from immutable CAD geometry. Save/reopen retains it, and replacement CAD
versions inherit the selected base appearance. OI uses the same colors for viewport
geometry and thumbnails.
