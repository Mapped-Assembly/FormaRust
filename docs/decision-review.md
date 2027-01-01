# Decision review for FormaRust

[Issue 412](https://github.com/Mapped-Assembly/FormaRust/issues/412) contains the original comparisons and pinned source excerpts. The first eleven fixes landed on `dev`. R012 covers stage verification. The review index below keeps the remaining 78 candidates separate from the 11 safeguards. Deferred rows describe tests to write before combining implementations. They do not establish defects.

## Merged comparisons

| Decision | Regression and passing checks |
| --- | --- |
| #404 | A rejected physics step must terminate the run and its receipt consistently. [PR 413](https://github.com/Mapped-Assembly/FormaRust/pull/413/checks) |
| #405 | Pause and resume may advance the revision but cannot add integrated steps. [PR 414](https://github.com/Mapped-Assembly/FormaRust/pull/414/checks) |
| #406 | Four-bar mass and inertia use inherited stock material. [PR 417](https://github.com/Mapped-Assembly/FormaRust/pull/417/checks) |
| #407 | Both table builders compare the full swept diameter against support width. [PR 418](https://github.com/Mapped-Assembly/FormaRust/pull/418/checks) |
| #408 | Partial evidence cannot authorize a push. Dock uses geometry identities. Body pairs also require complete body mapping. [PR 422](https://github.com/Mapped-Assembly/FormaRust/pull/422/checks) |
| #409 | The first reading starts the dwell clock. Mill completion and jam recovery both require the full measured span. [PR 423](https://github.com/Mapped-Assembly/FormaRust/pull/423/checks) |
| #410 | Recording and host batching preserve the duration of a Cartesian hold. [PR 421](https://github.com/Mapped-Assembly/FormaRust/pull/421/checks) |
| #411 | Live HTML requires supported visible geometry. Checkpoint saving remains available when a texture prevents HTML export. [PR 424](https://github.com/Mapped-Assembly/FormaRust/pull/424/checks) |

## R009 checkpoint identity ([PR 425](https://github.com/Mapped-Assembly/FormaRust/pull/425/checks))

A process archive carrying both process and assembly inventory previously passed the archive reader because it selected the first matching key. Replay still checked the resulting snapshot. The reader now rejects ambiguity before reconstruction. A sequence owns its entire inventory object. Batch and transfer each extend the ordinary warehouse journal and cannot coexist.

The [wire tags](../crates/forma-core/src/execution/live/profile.rs) remain at version 1. Capture selects the active controller. Import compares the declared profile against the pinned configuration and separately against the saved fields. The [archive tests](../crates/forma-core/src/execution/live/profile_tests.rs) use literal expectations for all twelve tags. The [project comparisons](../scripts/portability/verify_projects.py) exercise actual solver runs. Keep those checks independent.

## R010 body contact evidence ([PR 427](https://github.com/Mapped-Assembly/FormaRust/pull/427/checks))

With both report flags set, removing the bed from the 51st assembly proof sample or the gate from the 35th mill push sample previously allowed the controller to finish the step. An explicit zero could also bypass the missing body check.

The [body contact reader](../crates/forma-core/src/execution/body_contact.rs) checks both completeness flags and each participant’s current X coordinate before using a force. Only then does an omitted pair mean zero. Controllers requiring continuous evidence reject an unknown reading. A single transfer withholds credit for the missing reading and restarts its settling window while retaining any earlier verified push. Geometry contacts keep their separate participant markers.

## R011 jam recovery ([PR 429](https://github.com/Mapped-Assembly/FormaRust/pull/429/checks))

The ten-lane controller previously combined any earlier push with one gate reading at timeout. The [shared recovery policy](../crates/forma-core/src/execution/recovery.rs) requires simultaneous driver and gate pressure on the same payload for every tick of the pinned dwell. A dropped reading, a tick gap or a cleared stall breaks the window. Only a timed-out attempt with a permitted clearance can retry, once.

| Controller | Required pressure on both contacts | Required span |
| --- | --- | --- |
| Batch | Both positive | Program dwell, 180 ms on the transfer line (91 samples at 2 ms) |
| Mill | At least the equipment minimum, 30 N in the installed mill | Equipment dwell, 100 ms (35 samples at 3 ms in the boundary test) |

Each batch load tracks each permitted gate independently. The trace lists qualifying obstructions. The mill also requires a stationary skid away from the load point. Recovery leaves the completion and inventory rules unchanged.

## R012 stage verification

A batch could report a verified stage after every load settled even though motion timed out and the controller blocked. All six controllers now use [the same stage decision](../crates/forma-core/src/execution/stage.rs) for trace rows.

| Field | Meaning |
| --- | --- |
| `motion` | The scheduler reported `completed` or `timed_out`. |
| `physical_verified` | The observed stage met the controller's physical requirements, including applicable dwell and material checks, independently of motion completion. |
| `verified` | Motion completed and physical verification passed. |

A failed stage can still have independently delivered loads or a local assay failure. Per-load receipts, bench outcomes, retries and aggregate inventory counts retain their own meanings. Replay compares the original fields of older traces that uniformly lack `physical_verified`. For old batch rows only, replay compares the saved `verified` against the physical result.

## Deferred follow-ups

Each row scopes a separate comparison. The links identify the workstream or source for that follow-up. Reproduce a difference on current code before changing a physical policy.

| Audit IDs | Follow-up | Required comparison |
| --- | --- | --- |
| R013–R017 | [Inventory and custody](../crates/forma-core/src/factory/inventory.rs) | Trace the same lot from request through completion across a checkpoint. Compare owner, reservation scope, parent lots, event times and the source of physical authority. |
| R018–R023 | [CAD decisions](https://github.com/Mapped-Assembly/FormaRust/issues/312) | Branch twice from an older plate. Check rotated support, guide margins, zero inertia, unknown finish versions and an inverted second triangle with isolated fixtures. |
| R024–R031 | [Host behavior](https://github.com/Mapped-Assembly/FormaRust/issues/372) | Check pre-download messaging separately from #411. Compare timeout recovery, invalid feedback, archive limits, missing poses, context restoration, interrupted writes and stale edits on each host. |
| R032–R038 | [Runtime ownership](https://github.com/Mapped-Assembly/FormaRust/issues/401) | Replay a dropped load and a wrong-owner command. Check timeout budgets, release order, waypoint bounds and planner decisions with equal clocks. |
| R039–R048 | [Geometry and clearance](https://github.com/Mapped-Assembly/FormaRust/issues/363) | Compare units, winding, transforms, collision exemptions, density and support. Use paired inputs on either side of tolerance, edge-incidence, quantization and convexity boundaries. |
| R049–R059 | [Physics adapters](https://github.com/Mapped-Assembly/FormaRust/issues/126) | Compare one compiled model across hosts with missing fields, asymmetric contacts and active limits. Check grasp ownership, mapped goals, restart vectors, controls and receipt identity before sharing adapters. |
| R060–R061 | [WASM callbacks](../crates/forma-wasm/src/lib.rs) and [Python packaging](../scripts/package_demo.py) | Exercise malformed poses and callback exceptions for each solver. Compare the installed client with a clean extracted demo outside the checkout before replacing the identical Python modules. |
| R062–R067 | [Planning and service utilities](../scripts/portability) | Compare planner admission and budgets. Preserve independent HTML and STEP readers, per-format byte limits and lock lifetime under competing jobs. |
| R068–R070 | [Blend boundaries](../crates/forma-core/src/workbench/blend) | Run roof-pair, rim-gap and coincident-crossing cases across builders. Retain algorithm-specific degree and regularity constraints. |
| R071–R075 | [Secondary paths](../bindings/studio) | Reopen inspectors repeatedly and check listener disposal. Separately test stale ledger revisions, word boundaries, ordered artifact hashes and the 1,800-face limit. |
| R076–R078 | [Browser physics](../bindings/browser/index.js) | Reverse contact ordering and compare force keys. Test an encoder after a complete turn and evaluate pose candidates in reverse order to detect leaked scratch state. |
| R079–R086 | [Build and verification](https://github.com/Mapped-Assembly/FormaRust/issues/419) | Compare bundle inventories and test collection before sharing build setup, fixture creation, validators or runners. Preserve independent oracles, viewports and installation jobs. |
| R087–R090 | [Secondary readers and geometry](../crates/forma-core/src/workbench) | Interrupt recovery under a reader lock, restart both workers independently, and compare perimeter order and STEP placements on asymmetric parts. |

## Intentionally distinct checks

| ID | Reason to retain the distinction |
| --- | --- |
| K001 | A transient proof-load interruption resets dwell. Losing a latch can invalidate the trial permanently. |
| K002 | Internal custody preserves a lot for later work. External shipment ends local custody. |
| K003 | A scheduled position can advance a plan. A physical transfer requires sensor evidence. |
| K004 | Publication and editing must each enforce clearance because clients can enter through either boundary. |
| K005 | Replay establishes that the saved vector is reachable. Readback establishes that the solver installed it exactly. |
| K006 | Static and swept certificates use different sign predicates despite shared subdivision. |
| K007 | Command retries and lifecycle retries protect separate revisions and side effects. |
| K008 | Agent proposals have a tighter search budget than the production planner. |
| K009 | Truck and receiving authority each require a negative test to isolate authorization failures. |
| K010 | Native and browser instance editing need separate I/O adapters around the same core eligibility rule. |
| K011 | Distinct cutting fixtures protect different geometric expectations. Preserve both independent assertions. |
