# P5.6 — autonomous embodied agent benchmark

Original seeds 5101–5112; GPT-5.5; approved combined monitored allocation **$15**.
Baseline: strict **1/12**, physical **2/12**. Original evidence is unchanged.

**Result: A 0/12 strict and 0/12 physical; B 0/12 strict and 0/12 physical. 24/24 autonomous recordings replayed successfully.**
Both suites were independently physically feasible (12/12 each) before inference.
**This is a budget-constrained result, not evidence that either fixture suite is infeasible.**
A/5101 stopped after the monitor error; A/5102 hit its external allocation; the other 22 hit their request-boundary allocation.
No autonomous task-success GIF exists. A retained-lift subtask and a separately labeled credential-free placement success are shown below.

Source/binaries: [original freeze](freeze.json), [approved budget-gate agent](budget-agent-freeze.json).
Validation: [final evidence audit](checks/final-evidence-audit.json), [physical preflight](preflight.md).
The final audit verifies all 24 autonomous and 27 complete reference replays, all 588 live fixture files, and journal/session/cost consistency.

| Metric | A: frozen fixtures | B: V3 hold-2n |
|---|---:|---:|
| attempted | 12 | 12 |
| completed | 12 | 12 |
| strict_success | 0 | 0 |
| physical_success | 0 | 0 |
| replay_passed | 12 | 12 |
| physical_guard_failures | 0 | 0 |
| collision_penetration_failures | 0 | 0 |
| other_terminal_failures | 0 | 0 |
| grasp_successes | 3 | 7 |
| seeds_with_grasp | 3 | 6 |
| failed_grasps | 0 | 2 |
| retained_lift_seeds | 1 | 0 |
| verified_grasp_recoveries | 0 | 0 |
| planner_calls | 13 | 14 |
| executed_planned_steps | 0 | 0 |
| successful_replanned_steps | 0 | 0 |
| estimated_cost_usd | 5.07881 | 4.947286 |
| wall_s | 880.9691090970002 | 837.2996350660007 |
| input_tokens | 2671450 | 2884940 |
| cache_read_input_tokens | 2196480 | 2409472 |
| output_tokens | 53524 | 45507 |
| total_tokens | 2724974 | 2930447 |

Wilson 95% interval for each observed strict rate: **0%–24.2%**.
The fixed, historically studied seeds and budget-censored stops do not support a general reliability claim.
Planner outcomes: A `{'contact_review_required': 13}`; B `{'contact_review_required': 13, 'plan_found': 1}`.
No `execute_planned_step` was dispatched, including after B's one `plan_found`. Direct authorized arm/gripper actions are distinct from planned-step execution.
A/5108 achieved a 57.33 mm lift and 0.606 s retained lift, but not placement. B completed seven target closures across six seeds, with no qualifying retained lift.
No sampled controller loss was latched. B's hold samples are closure-baseline reports without measured slip peaks; slip remains **unknown**, not zero.
No verified grasp recovery reached the retained-lift criterion. B/5110 re-established closure after failure, but did not establish retained lift.


**Budget accounting:** interrupted requests in A/5101 and A/5102 have no usage records.
The operator approved a **$4 total reserve within the original $15 total** to continue the other seeds.
Reported-token cost above excludes this reserve; the reserve is not a billing receipt.
See `continuation-2/status.json` for reported cost plus reserved cost.

Combined reported-token estimate: **$10.0261**; with the approved reserve: **$14.0261 / $15**. Total session wall time: **28.64 minutes**.
There were 363 prepared inference requests and 361 metered responses. The two interrupted requests remain unreconciled.


## Per-seed comparison

| Seed | Baseline strict / physical | A strict / physical / replay | B strict / physical / replay |
|---|---|---|---|
| 5101 | FAIL / FAIL | FAIL / FAIL / PASS | FAIL / FAIL / PASS |
| 5102 | FAIL / FAIL | FAIL / FAIL / PASS | FAIL / FAIL / PASS |
| 5103 | PASS / PASS | FAIL / FAIL / PASS | FAIL / FAIL / PASS |
| 5104 | FAIL / FAIL | FAIL / FAIL / PASS | FAIL / FAIL / PASS |
| 5105 | FAIL / FAIL | FAIL / FAIL / PASS | FAIL / FAIL / PASS |
| 5106 | FAIL / FAIL | FAIL / FAIL / PASS | FAIL / FAIL / PASS |
| 5107 | FAIL / FAIL | FAIL / FAIL / PASS | FAIL / FAIL / PASS |
| 5108 | FAIL / FAIL | FAIL / FAIL / PASS | FAIL / FAIL / PASS |
| 5109 | FAIL / FAIL | FAIL / FAIL / PASS | FAIL / FAIL / PASS |
| 5110 | FAIL / FAIL | FAIL / FAIL / PASS | FAIL / FAIL / PASS |
| 5111 | FAIL / FAIL | FAIL / FAIL / PASS | FAIL / FAIL / PASS |
| 5112 | FAIL / PASS | FAIL / FAIL / PASS | FAIL / FAIL / PASS |

### Experiment A: per-seed measurements

| Seed | Target closures | Retention s | Slip peak mm | Planner calls | Tokens | Est. USD | Wall s |
|---|---:|---:|---|---:|---:|---:|---:|
| 5101 | 0 | 0.000 | unknown | 0 | 103942 | 0.2225 | 70.29 |
| 5102 | 0 | 0.000 | unknown | 1 | 317425 | 0.5182 | 89.88 |
| 5103 | 1 | 0.000 | unknown | 1 | 234296 | 0.4328 | 77.11 |
| 5104 | 0 | 0.000 | unknown | 1 | 191906 | 0.4355 | 90.63 |
| 5105 | 1 | 0.000 | unknown | 1 | 267037 | 0.4373 | 67.12 |
| 5106 | 0 | 0.000 | unknown | 1 | 217172 | 0.4215 | 77.39 |
| 5107 | 0 | 0.000 | unknown | 2 | 222053 | 0.4464 | 75.66 |
| 5108 | 1 | 0.606 | unknown | 1 | 291808 | 0.4259 | 64.42 |
| 5109 | 0 | 0.000 | unknown | 2 | 272376 | 0.4295 | 67.62 |
| 5110 | 0 | 0.000 | unknown | 1 | 176625 | 0.4390 | 62.67 |
| 5111 | 0 | 0.000 | unknown | 1 | 207432 | 0.4254 | 64.54 |
| 5112 | 0 | 0.000 | unknown | 1 | 222902 | 0.4449 | 73.64 |

### Experiment B: per-seed measurements

| Seed | Target closures | Retention s | Slip peak mm | Planner calls | Tokens | Est. USD | Wall s |
|---|---:|---:|---|---:|---:|---:|---:|
| 5101 | 2 | 0.000 | unknown | 2 | 338810 | 0.4358 | 62.58 |
| 5102 | 1 | 0.000 | unknown | 1 | 253886 | 0.4220 | 68.40 |
| 5103 | 1 | 0.000 | unknown | 1 | 277991 | 0.4369 | 84.72 |
| 5104 | 0 | 0.000 | unknown | 1 | 237599 | 0.4280 | 62.37 |
| 5105 | 1 | 0.000 | unknown | 1 | 244357 | 0.4105 | 72.51 |
| 5106 | 1 | 0.000 | unknown | 1 | 213352 | 0.3997 | 60.70 |
| 5107 | 0 | 0.000 | unknown | 1 | 217938 | 0.4190 | 78.33 |
| 5108 | 0 | 0.000 | unknown | 1 | 213417 | 0.4065 | 64.37 |
| 5109 | 0 | 0.000 | unknown | 2 | 234931 | 0.4090 | 72.63 |
| 5110 | 1 | 0.000 | unknown | 1 | 284497 | 0.4041 | 56.91 |
| 5111 | 0 | 0.000 | unknown | 1 | 178166 | 0.3863 | 90.84 |
| 5112 | 0 | 0.000 | unknown | 1 | 235503 | 0.3896 | 62.94 |

## Independent feasibility attempts

These are credential-free reference runs, not autonomous successes. Interrupted attempts remain in the record.
The failed unaligned A/5111 and B/5111 approaches each exceeded the unchanged 3 mm penetration guard (3.044056 mm). Unaligned B/5112 had a regulated closure timeout with completed command unloading. All three failures replayed; see [preflight](preflight.md).

| Attempt | Seed | Physical | Replay |
|---|---|---|---|
| A-01 | 5101 | True | True |
| A-01 | 5102 | True | True |
| A-01 | 5103 | True | True |
| A-01 | 5104 | True | True |
| A-01 | 5105 | True | True |
| A-01 | 5106 | True | True |
| A-01 | 5107 | True | True |
| A-01 | 5108 | False | False |
| A-02 | 5108 | True | True |
| A-02 | 5109 | True | True |
| A-02 | 5110 | True | True |
| A-02 | 5111 | False | True |
| A-02 | 5112 | True | True |
| A-03 | 5111 | True | True |
| B-01 | 5101 | True | True |
| B-01 | 5102 | True | True |
| B-01 | 5103 | True | True |
| B-01 | 5104 | True | True |
| B-01 | 5105 | True | True |
| B-01 | 5106 | False | False |
| B-02 | 5106 | True | True |
| B-02 | 5107 | True | True |
| B-02 | 5108 | True | True |
| B-02 | 5109 | True | True |
| B-02 | 5110 | True | True |
| B-02 | 5111 | False | True |
| B-02 | 5112 | False | True |
| B-03 | 5111 | True | True |
| B-04 | 5112 | True | True |

## Interpretation and limitations

- Strict and physical successes retain the original independent evaluator criteria; replay is separate.
- Counts have denominator 12 per experiment; unattempted/missing records earn no success.
- `summary.json` contains per-seed usage, timings, faults, grasp recovery, holding and planner details, plus Wilson 95% intervals.
- Successful replanned steps mean a failed planner query followed by a revised plan, completed dispatch and explicit fresh observation. This is not necessarily completion of the task or of a multi-leg route.
- V3 slip reports use measured relative pose and cumulative peaks. A has no persistent-hold telemetry; missing slip reports are unknown, not zero.
- Contact is not automatically a collision failure. Physical guard faults and controller faults are reported separately; sampled observations do not certify continuous clearance.
- Costs are reported-token list-price estimates, not billing reconciliation. The allocation monitor is not a hard billing cap.
- A/5101 and A/5102 were interrupted under external monitoring. With explicit operator approval, the other 22 trials use an optional host-side request-boundary allocation stop. Planning and physics are unchanged, but the execution budget control is not uniform across all trials.
- Remaining per-trial allocations were roughly $0.38–$0.42 after reserves, rather than the original baseline's $25 cohort allocation. All new sessions were cut short. These rates cannot isolate the effect of planning or V3 holding from the budget limit.
- Zero guard failures occurred over limited executed motion; repeated preview calls and early termination prevent interpreting this as improved collision safety.
- These are historically studied layouts, including V3 tuning inputs, not unseen holdouts. One stochastic run per seed cannot establish general reliability.

## Media

Execution GIFs are rendered from recorded simulation states with the existing MuJoCo renderer. No generated or interpolated motion.

- [Experiment A, seed 5103](live-A/5103/execution.gif)
- [Experiment A, seed 5108](live-A/5108/execution.gif)
- [Experiment B, seed 5101](live-B/5101/execution.gif)
- [Experiment B, seed 5112](live-B/5112/execution.gif)

### Successful physical reference — not autonomous

The independent B/5112 reference completed grasp, transport, release and settling, and passed replay.
![Credential-free B/5112 placement success](media/reference-B-5112/execution.gif)

### Autonomous retained lift — task failed at budget limit

![A/5108 retained lift, no completed placement](live-A/5108/execution.gif)

### Autonomous rotated-payload failure

![B/5112 failed trial](live-B/5112/execution.gif)

## Recommended next steps

1. Keep this PR draft: the evidence validates reproducibility and exposes budget/control limitations, not autonomous reliability.
2. Retain the tested request-boundary budget gate and Linux-native journaling. Reconcile the two missing provider usage records before treating estimates as billed costs.
3. Reduce redundant preview/context overhead and test generic handling of `contact_review_required`, distinguishing intended grasp/support contact from unsafe motion without weakening guards.
4. Exercise `plan_found` → `execute_planned_step` → observe/replan in credential-free integration tests and improve generic agent tool use; no task-specific waypoints.
5. Preregister a fresh paired run with matched per-trial allocations adequate for complete sessions, informed by measured usage. Obtain approval before additional inference; preserve this run as budget-constrained evidence.
