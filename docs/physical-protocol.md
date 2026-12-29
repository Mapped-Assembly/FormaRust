# Transfer acceptance protocol for #124

Frozen before the baseline rerun and the first changes to the paired line.
Amend this protocol in a separate review before scoring a different model.
These are simulation regression limits. No measured warehouse data informed them.

## Historical control

Build [#123 at 3585b34](https://github.com/Mapped-Assembly/FormaRust/tree/3585b342e7276a7480e0dcf1219c524800d17112).
Keep the four files in `fixtures/feedback-transfer` and
[`verify_transfer.py`](https://github.com/Mapped-Assembly/FormaRust/blob/3585b342e7276a7480e0dcf1219c524800d17112/scripts/html/verify_transfer.py)
unchanged. Run all six scenarios with native and offline browser MuJoCo 4.1.0.
Use the same deterministic initial state and controller, no random seed, a
2 ms physics step and a 1 ms inventory tick. Compare the full factory records
exactly and terminal carton coordinates within 0.2 mm per axis, strictly.
Pause, resume and reset must pass the original checks with no HTTP requests.

The initial free carton weighs 0.08 kg. It starts at (28, 0, 15) mm.
The slide targets 100 mm at 65 mm/s with 0.25 mm tolerance. Require x in
[120, 126] mm, y within 3 mm of the lane center, z in [13, 17] mm,
travel ≥ 90 mm, linear speed ≤ 0.005 m/s and angular speed ≤ 0.1 rad/s
for 180 ms. Allow 3.5 s per attempt. Compare recorded dwell with 0.1799 s
and receipt milliseconds with the ledger tick to within 0.000001 ms, as in
the original verifier. Do not infer release or support from these gates.

| Scenario | Required decision | Physical transfers | Virtual dispatches |
| --- | --- | ---: | ---: |
| Clear | Complete on first attempt | 1 | 1 |
| Fixed stop | Hold | 0 | 0 |
| Raised pusher | Hold | 0 | 0 |
| Movable barrier | Clear once, then verify | 1 | 10 |
| Jammed barrier | Clear once, then hold | 0 | 9 |
| Raised pusher with barrier | Hold without clearance | 0 | 9 |

For the last three trials one physical carton occupies slot 3 and nine other
cartons use a virtual bypass. Only a missed slide target and positive obstacle
contact permit clearance. Choose the 50 mm lift over 75 mm at 80 mm/s,
require the blocked carton between 64 and 66 mm at 3.50 ± 0.01 s, and
finish before 7.01 s. A miss leaves the carton at 28 mm within 0.0001 mm.
On failure retain the reservation and pending dispatch. Keep failed attempts
and unresolved stock as separate observations about the same item.
Count a virtual dispatch following a measured transfer only as dispatch.
Exclude the independent blank-to-spare job from carton counts.

## Paired ten-carton line

Preserve [#127](https://github.com/Mapped-Assembly/FormaRust/pull/127) as a
separate comparison. Run one clear control and the same four interventions
on lanes 2 and 9. Use one MuJoCo world per trial. Keep the 120 mm lane pitch,
1.5 N forward thrust limit, drive kv of 12 and original motion bounds.
Require complete contact telemetry, bed support ≥ 0.70 N and zero pusher
force throughout the 180 ms dwell. Allow 0.000001 s numerical tolerance on
reported dwell and 0.00001 ms on receipt-to-tick alignment. Check separation
and support again at the terminal sample. Each unique accepted receipt must
match its job, entity, tick and run in one transfer event. Dispatch is virtual.

| Intervention from the clear line | Required result |
| --- | --- |
| None | 10 accepted transfers |
| Move one barrier into the path | 10 after one measured recovery |
| Also limit barrier force to ±0.001 N | 9 and one held after the retry |
| Raise one pusher to 60 mm | 9 and one held without clearing |
| Cancel the obstructed trial at 2,400 ms | 9 and one held for reconciliation |

Keep the selected lane in the input, outside the controller. Save raw reports,
inputs and failures. Reject missing, repeated, stale, unsupported, still-loaded
and wrong-entity evidence. A declared contact requirement must survive edits
to the action package. Missing, weaker or substituted contact gates must fail
before motion. No comparison here establishes continuous replenishment,
physical truck loading or hardware accuracy.

## Measuring the paired line

This section describes the additional evidence for the same nine trials.
The historical #123 comparison and the #127 controller, force thresholds
and motion budgets above stay fixed. The ten dock receipts are the physical
scope. Dispatch in this comparison remains a separate virtual operation.
The [truck trials](../scripts/html/README.md#physical-truck-dispatch)
exercise physical dispatch separately.

### Evidence in the Rust runtime

Each lane starts with its own stock reservation. Its pinned slide must
produce positive payload contact during this attempt. The 30 mm carton
must then separate from the face, remain supported and satisfy the pinned
motion conditions for the full dwell. The face extends 8 mm beyond the
pusher origin, so the center separation must exceed 23 mm on the stroke axis.
Only a complete contact collection with known participants may omit a
zero-force pair. A clearance command requires measured obstruction contact
and a stalled slide. Retrying clears the previous push and dwell.

The Rust executor freezes the accepted lane sample and links its receipt
to the entity and the ledger's `mujoco/<run_sha256>/<job>` evidence.
It checks that receipt against the lane before projecting inventory.
Jobs may finish on the same step or at different times. A second receipt
for a job, an unknown job, a changed reading or an earlier timestamp cannot
satisfy the projection. Each accepted carton stays on its bed under
observation while the remaining lanes run. Loss of support or clearance
stops the line for reconciliation. Prior receipts remain historical facts.

`transfer_evidence.jobs` maps each declared job to its entity, verdict,
receipt index and gate tick. The physical counts are disjoint. A timed-out
lane is failed, a cancelled pending lane is unresolved, and both retain
their stock locks. The virtual count covers completed timed jobs separately.
The report records the original attempt in `machines[job].recovery` and the
successful attempt's forces, pose and clock in `receipts`.

### Clock boundaries

`forma.execution-benchmark.v1` records headless native work in seconds.

| Field | Measurement |
| --- | --- |
| `simulated_s` | Final minus initial MuJoCo time, checked against steps × 0.002 s and the last feedback sample |
| `wall_s` | Monotonic elapsed time for execution and controller updates, excluding setup, final snapshot, serialization and file I/O |
| `mj_step_s`, `mj_forward_s` | Accumulated elapsed time inside integration and the post-step dynamics refresh |
| `solver_s` | Sum of both MuJoCo calls, included in wall time. This includes collision and dynamics work beyond constraint iterations. |
| `mj_step_iterations`, `mj_forward_iterations` | Constraint iterations summed across reported islands, sampled separately after each call |
| `render_s` | Zero for this headless host |

The legacy `wall_seconds` includes final report preparation. Neither wall
clock influences a controller, a ledger tick or host parity. CI checks
the clocks, positive solver work, complete iteration counters and report
digest. Wall time varies with hardware and runner load. Each host uses one
world per trial. The WASM check compares intermediate ledger prefixes and
final decisions against native and repeats every invalid binding.

The [reproduction commands](../scripts/html/README.md#headless-timing-and-wasm-parity)
regenerate the table below. The reference workload was measured on
[the #364 merge](https://github.com/Mapped-Assembly/FormaRust/commit/c3cb4a2e3abafa986e9434b61116e42fc3b0ef13)
and repeated with the additional checks. Each paired row applies to both
lane 2 and lane 9. The five rows cover nine runs.

| Trial | Verified | Failed | Unresolved | Virtual dispatches | Steps per run | Simulated seconds |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Open | 10 | 0 | 0 | 10 | 891 | 1.782 |
| Recovered | 10 | 0 | 0 | 10 | 2,388 | 4.776 |
| Jammed | 9 | 1 | 0 | 9 | 3,502 | 7.004 |
| Missed | 9 | 1 | 0 | 9 | 1,751 | 3.502 |
| Cancelled | 9 | 0 | 1 | 9 | 1,200 | 2.400 |
