# Scene edit commands

`Editor` is the single authority for a scene within a process session. Construct it
from a validated snapshot, submit `Command` values to `apply`, and read `scene()`.
There is no mutable snapshot accessor. The future service must share one editor
per scene and serialize requests with a mutex/actor; creating an editor per request
would discard history and retry protection.

## Request example

```json
{
  "schema_version": "0.1.0",
  "command_id": "move-table-1",
  "scene_id": "room-table",
  "expected_scene_revision": 0,
  "action": {
    "operation": "set_instance_transform",
    "instance_id": "table-01",
    "transform": {
      "translation_m": [3, 0, 1],
      "rotation_xyz_deg": [0, 30, 0]
    }
  }
}
```

Use `Command::from_json` to decode strict requests. Unknown operations, extra
fields (including on undo/redo), wrong types and unsupported surface frames fail
with `COMMAND_DECODE`; no mutation occurs. Unsupported schema versions fail with
`SCHEMA`. The fixture `fixtures/edit-commands.json` demonstrates all five operations.

## Supported behavior

| Operation | Meaning |
| --- | --- |
| `set_instance_transform` | Replace parent-relative pose; keep parent and source asset |
| `create_region` | Create a rectangular planning region with a scene or entity parent |
| `set_region_bounds` | Replace a region's parent-relative pose and XZ dimensions |
| `undo` | Restore the preceding committed layout as a new revision |
| `redo` | Restore the next undone layout as a new revision |

Parent references may resolve to instances or regions. No surface-relative frame,
CAD edit, reparenting, scaling or physical-simulation mutation is advertised.
`capabilities()` reports the operation names, frames and current edit availability.
Selection continues to use the independent selection API; it does not create edits.

Intrinsic XYZ Euler degrees match Three.js. Parent-relative world coordinates are
resolved through the entire graph. A region follows its parent without rewriting
its local pose or bounds. The noncommuting rotation fixture is independently
computed with Three.js matrices and checks this convention.

## Atomicity, revisions and retries

Every new command checks the scene identity, current revision and runtime gate.
The editor constructs a candidate snapshot, validates it and resolves world origins
and region corners before committing. Any rejection leaves snapshot, undo/redo
stacks and successful-command receipts unchanged. Arithmetic overflow is rejected.
Every accepted command, including a same-value edit, increments revision once.

Only successful command IDs are reserved. Retrying an identical successful request
returns its original receipt even if the current scene has advanced or the edit was
undone. It never reapplies the change. The receipt's `scene_revision` is therefore
the revision originally produced, **not** the current head; fetch `scene()` to read
current state. Reusing that ID with a different payload is `COMMAND_ID_REUSED`.
Failed requests do not reserve IDs; clients may correct and retry them.

New commands with stale preconditions return `REVISION_CONFLICT` and identify the
current revision in the message. Refresh and deliberately resubmit; do not blindly
overwrite another client's edits. Revision exhaustion returns `REVISION_OVERFLOW`.

Undo and redo are themselves revision-checked, retry-safe commands. Revisions never
decrease. Successful ordinary edits clear the redo branch; failed edits do not.
Empty history returns `NOTHING_TO_UNDO` or `NOTHING_TO_REDO`.

## Lifecycle and scope limits

The host must call `set_simulation_active(true)` when an external simulation is
active. New edits (including undo/redo) then fail with `SIMULATION_ACTIVE`. The core
does not detect or control a running simulator. Returning a cached receipt remains
allowed because it does not mutate state. Pausing the host runtime can reopen edits.

History stores instance/region layouts only. Asset geometry and the original OI
archive are not changed or duplicated in history. Regions are planning areas;
these commands do not claim to update collision or support geometry.

Receipts and history live for the lifetime of one `Editor`; reopening a snapshot
starts a new history/idempotency session while preserving scene revision. They are
not durable yet. History and receipt retention are unbounded in this bootstrap;
the production service must define session limits before long-lived public use.
Persistence/recovery and the HTTP interface belong to #6 and #4 respectively.
