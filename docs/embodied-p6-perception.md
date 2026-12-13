# P6.1 — Structured perception at decision points

Generic Goose sessions call `observe` to read the native service. Every call
gets a fresh scoped observation and consumes a tool attempt. The host keeps
the complete measurement for authorization, evaluation and replay. This
projection runs only on explicit reads and schedules no inference or physics.

## Reading an observation

- `observe({})` returns the compact P5.7 snapshot on the first read. Its
  `perception` header contains `kind: snapshot` and a session-local sequence
  starting at 1. Replace the entire prior view.
- A `delta` names the preceding `base_sequence` and `base_revision`. Check
  both against the last observation in this session. Replace each listed
  entry in `observation.objects` and `observation.axes` by ID. Replace every
  other supplied observation field as a whole. Omitted fields are unchanged.
  Empty collections clear old readings and null means unknown. Use the
  new header's sequence for the next read.
- Identity, time, contact pairs and their forces, gripper forces, sparse
  normal forces and grasp state are repeated when present. Never merge
  individual force entries across reads. A dropped zero-force entry must
  not leave an old positive force in memory.
- If the base is missing or uncertain, call `observe({"full_snapshot":true})`.
  The host also sends snapshots on reads 1, 9, 17 and so on, on incompatible
  revisions, scene, frame, permissions or scope, or when a delta would
  not be smaller. Refreshing does not reset preview or action budgets.
- Startup telemetry, action receipts and predictions never serve as a base.
  Observe again after each action. Legacy sessions keep their previous output.

## Checking the contract

Run `cargo test --locked --manifest-path spikes/goose/Cargo.toml --bin live_reasoning`.
The Goose workflow also runs the [native P5.7 checks](embodied-p5.7-settled-planning.md).
It reconstructs every recorded observation across the 24 archived sessions
and checks the actual tool responses before and after all 27 planning cases.
In the workflow artifact, `context.json` compares `p57_observation_bytes` with
`p6_observation_bytes` for the same observations, counting the P6 headers.
These are serialized observation bodies. Token use, model behavior and
billing require separate measurement.

This phase uses structured data only. Optional image capture with measured
cost is separate work. No camera runs continuously.
