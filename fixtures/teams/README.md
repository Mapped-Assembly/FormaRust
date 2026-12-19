# Shared material exchange (P1.6)

Build the native service with [MuJoCo](../../docs/physical-sandboxes.md) and set its shared library path. From the repository root, use a fresh output directory.

```sh
python scripts/test_material_exchange.py
python scripts/check_material_exchange.py target/release/forma-service fixtures/teams /tmp/exchange
```

Pass `--case split` to run one variant. Each directory contains the opening world, generated machine package, compressed session with observations, and report with proposals, grants, settled positions, reactions and replay verdict.

Two red handlers try to put two 600 g crates across a travel lane. Two blue handlers try to clear it for three construction robots. All seven robots and both passive free bodies exist at reset. The crates are movable stock, separate from the shelter components.

Both teams run the same deterministic Python policy. The fixture supplies drives, footprints, faces, budgets and target coordinates. Each round, handlers bid on aligned loads by distance gained, then approach cost. A central allocator rotates first choice and reserves each handler, load and swept region exclusively. Compatible pushes share a single native dispatch. FormaRust runs MuJoCo throughout transfer, retraction, travel, assembly and load testing.

A move requires measured bumper force during displacement, settling near the goal and release. Each successful push costs one credit. Re-observation can change the selected load or leave an agent idle. When bidding stops, measured stock and parked handlers constrain subsequent routes. No team or scene identifier selects behavior in the policy.

| Case | Expected observation |
| --- | --- |
| default | Six pushes with teammates working concurrently and a clear route |
| split | One crate starts farther across the lane. Opponents work concurrently and a detour remains |
| short | Blue has two credits. Five pushes leave a detour |
| broken | Suppressing a bumper collision must reject the first transfer |

The checker derives attribution and overlap from force and motion samples and checks native replay even for the negative control. The fixture requires over 0.2 s of simultaneous contact-driven motion for concurrency and over 100 mm of lateral travel for a detour.

The opening exchange is limited to, fixed-facing pushes in parallel lanes before construction. Goals are supplied, with full state observations and centralized reservations. There is no learning, free-form grasping, or ongoing interference in this opening-only mode. The existing deadline match remains separate.

## Continuous competition (P1.7)

```sh
python scripts/check_material_exchange.py target/release/forma-service fixtures/teams /tmp/contest --continuous
```

Use `--case narrow` to isolate a recovery. The runner writes a complete `world` for each case, suitable for another run with `scripts/servo_assembly.py`. The optional `materials.per_trip` setting enables competition during live navigation. The default fixture retains the P1.6 opening exchange.

The same bidders now see the latest settled poses at each eligible travel decision. The allocator checks the entire push and return against every parked and active builder. If only the proposed leg conflicts, the builder holds position while the push executes. After release, the planner replaces the old footprints, discards the proposed leg and searches again. A recovered route gets one protected leg. When search finds no route, another safe push can reopen the lane. Exhausted recovery options stop the run before any blocked travel is dispatched. Invalid geometry and missing physical evidence remain errors.

Disjoint moves use one multi-axis native command. The controller checks measured sweeps, carrier drift during holds, contact, release and credit consumption in the same physics session. Each team has a total move budget and can spend at most two moves on each approach or departure in these cases. The round limit bounds the entire contest.

| Case | What to check |
| --- | --- |
| live | Both teams challenge the approach and return. Later pushes overlap the paired approach |
| narrow | No detour fits. Both crates must be cleared to resume each trip |
| limited | One blue counter-move leaves a detour. A push overlaps the return |
| stall | Same reduced budget in the narrow corridor. No safe route remains |
| fault | A disabled counter-pusher contact invalidates the attempted recovery |

Inspect `exchange` in the report for each proposal, grant, interrupted plan, release time and replacement route. An empty path means the geometric search found no route. Compare with `travel` for the actual resumed leg. The checker counts concurrent motion only when a moving load has positive bumper force while a builder is also moving.

Decisions occur at travel boundaries. In-flight servo commands and tool strokes run to completion. This mode retains centralized reservations, fixed-facing pushes, observed state and deterministic goals. It does not model strategic learning or arbitrary mid-stroke preemption.
