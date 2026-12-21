# P8 live embodied-agent generalization results

**Autonomous strict success: 6/10 (60%).** Privileged scripted holdout reference: 10/10.

## Protocol and provenance

- Source commit: `73903b2e961b5d7fca6a442c9ebdb6be557aeacb` (merged #77; parent epic #52).
- GPT-5.5, Rust 1.95.0, MuJoCo 3.3.7, canonical native FormaRust service.
- Ten first attempts: seeds 8201/8202 across five families. No retries or agent optimization.
- Both roles share physical state, action history, deadline and allocation; the receiver starts a fresh conversation and observes the existing scene.
- Public objectives and scoped observations only; private rubrics and scripted reference commands are not supplied to Goose.
- User-approved allocation: $2/case, $20 nominal, with final-request overshoot risk.
- Unchanged limits: 240 s, 100 tool attempts, 40 mutation attempts, 80 inference requests, 4096 output tokens/request, 1,000,000 cumulative reported tokens.
- Development reference passed 4/4 before inference. All 10 live and 10 holdout reference recordings independently scored and natively replayed.
- The trial-4 postprocessing error and host-only continuation are documented below; the original error remains in the evidence.

Evidence: [protocol](../evidence/embodied-p8/live/protocol.md), [freeze](../evidence/embodied-p8/live/freeze.json), [runner summary](../evidence/embodied-p8/live/holdout/summary.json), [derived measurements](../evidence/embodied-p8/live/analysis.json), [audit](../evidence/embodied-p8/live/audit.json).

## Success by family

| Family | Live | Scripted |
|---|---:|---:|
| selection | 2/2 (100%) | 2/2 |
| counterweight | 2/2 (100%) | 2/2 |
| assembly | 1/2 (50%) | 2/2 |
| handoff | 0/2 (0%) | 2/2 |
| team_stack | 1/2 (50%) | 2/2 |

## Per-seed results

| Seed | Family | Strict | Estimated USD | Tools | Agent wall s | Recorded sim s | Failure class |
|---|---|---|---:|---:|---:|---:|---|
| 8201 | selection | pass | 0.520957 | 34 | 109.08 | 15.560 | — |
| 8201 | counterweight | pass | 0.552189 | 30 | 119.62 | 14.860 | — |
| 8201 | assembly | fail | 0.958830 | 52 | 163.27 | 29.294 | reported_token_limit |
| 8201 | handoff | fail | 1.025266 | 62 | 194.07 | 19.704 | physical_guard_fault |
| 8201 | team_stack | fail | 0.949998 | 62 | 180.96 | 25.570 | physical_guard_fault |
| 8202 | selection | pass | 0.541479 | 36 | 95.22 | 14.330 | — |
| 8202 | counterweight | pass | 0.504684 | 35 | 101.18 | 14.210 | — |
| 8202 | assembly | pass | 0.893286 | 44 | 109.35 | 28.540 | — |
| 8202 | handoff | fail | 1.175049 | 78 | 188.28 | 24.350 | reported_token_limit |
| 8202 | team_stack | pass | 1.195212 | 71 | 205.68 | 28.828 | — |

Seed 8201: 2/5.

Seed 8202: 4/5.

## Cost, calls and timing

- Total reported-token estimate: **$8.316950**; per trial: **$0.831695**.
- Cohort cost per successful task (failures included): **$1.386158**.
- Mean inference cost among successful trials only: $0.701301.
- Average tool attempts: **50.4**; agent wall time: **146.67 s**; recorded simulated time: **21.525 s**.
- Average full trial time including evaluation/replay: 154.60 s.
- Reported tokens: 7,017,484 input (6,351,360 cached), 60,355 output.
- Usage complete for 10/10 sessions; 484 requests and 484 usage records.

Costs use the frozen runner's $5/M input, $0.50/M cached input and $30/M output rates and long-context rule. These are estimates, not reconciled billing. Token counts include repeated context, not unique information. Wall measurements come from a shared WSL host with some overlapping offline compilation/rendering.

## Physical failures and recoveries

- Strictly successful trials: 6/10. Trials satisfying recorded physical checks when protocol/terminal flags are excluded: 7/10 (diagnostic only; not credited as autonomous successes).
- Recorded physical guard faults: 2.
- Grasp closures: 18; failed/noncompleted closures: 1.
- Post-failure regrasp attempts: 0; verified recoveries: 0.
- Additional closure attempts without an intervening release: 1 (a recovery-attempt proxy, not a verified recovery).

Recovery requires observed feedback, regrasp and a measured 35 mm lift retained for 0.5 s before release; a later close alone is not counted. Lack of a runtime holding-status field is not evidence that no slip occurred.

- 8201/handoff, event 61: EXECUTION at runtime: Physical penetration limit exceeded; measured penetration 3.7319504689055787 mm, limit 3.0 mm. Recorded diagnostic is retained.

- 8201/team_stack, event 61: EXECUTION at runtime: Physical penetration limit exceeded; measured penetration 3.8278481092726464 mm, limit 3.0 mm. Recorded diagnostic is retained.

## Observable reasoning and planning failures

Failure classifications (may overlap): `{'reported_token_limit': 2, 'physical_guard_fault': 2}`.
Planner response counts: `{'contact_review_required': 36, 'plan_found': 37, 'no_plan_found': 2}`.

8201/assembly established the requested physical stack, but cumulative reported tokens reached 1,011,525 before protocol completion. It remains a strict failure. The budget's generic terminal message is distinguished from a physical fault using counters, receipts and independently measured placements.

8201/handoff staged the correct object, then the receiver's transport ended in a floor penetration fault. The renderer stops at recorded valid states; it does not invent final feedback or render the rejected sample as accepted state. Private internal model reasoning is unavailable; causal claims are limited to observable decisions, commands, receipts and measurements.

In 8201/handoff, events 48–60 include repeated `contact_review_required` responses and a `no_plan_found` response. Event 61 then directly calls `move_end_effector` toward green and faults. In 8201/team_stack, the receiver first closes with `position: 25`, lifts, receives a `no_plan_found` result and a `predicted_physical_fault` preview, then closes again with `position: 0` at event 61 and faults against the floor. These are concrete planning and grasp-recovery decisions to investigate, not evidence that the planner or runtime should accept unsafe contact.

## Multi-agent handoff performance

| Case | Handoff boundary recorded | Sender physical checks | Receiver physical checks | Strict task |
|---|---|---|---|---|
| 8201/handoff | True | true | false | False |
| 8201/team_stack | True | true | false | False |
| 8202/handoff | True | true | false | False |
| 8202/team_stack | True | true | true | True |

Role physical checks are diagnostic placement measurements. The canonical scorer also applies session-wide protocol/terminal flags to each role, so a receiver fault can make the sender's strict role score false even after valid staging. The table does not change official scoring. Shared identity and ordered commands are covered by native replay.

## Host-side interruption

After 8201/handoff, the original runner had already saved, replayed and scored the failure, but raised `'NoneType' object is not subscriptable` when reading `final_state.observation.time_s`. The wrapper stopped before the next trial. [The original summary](../evidence/embodied-p8/live/interrupted-summary.json) is preserved. Six pending cases continued through the same runner functions with explicit nullable-final-state metadata. There was no retry, changed physics, changed scoring or new agent build.

## Comparison and limitations

The privileged reference achieved 10/10 versus live 6/10. This establishes fixture feasibility, not comparable autonomy: the reference has private coordinates, joint conventions and rubric access. Two public seeds per family are too few to establish broad generalization or hardware transfer. Sequential roles share one gantry; this is not simultaneous multi-robot control.

## Next engineering priorities

1. Reduce cumulative context/token overhead and reserve capacity for final observation and completion. Evaluate changes in a separately frozen follow-up.
2. Investigate grasp retention, receiver transport geometry and responses to `contact_review_required`/predicted faults. Measure slip and closure semantics before direct motion or reclosure; keep physical guards unchanged.
3. Make benchmark postprocessing tolerate fault-withheld final feedback and support explicit resume of unattempted cases with immutable attempt ledgers.
4. Report role-local physical completion alongside session-level strict success, and expand unseen seeds/compositions after this baseline.

## Recorded-state playback

- [Selection success GIF](../evidence/embodied-p8/live/playback/8201-selection/execution.gif) · [offline OpenIndustries player](../evidence/embodied-p8/live/playback/8201-selection/index.html)
- [Assembly strict failure GIF](../evidence/embodied-p8/live/playback/8201-assembly/execution.gif) · [player](../evidence/embodied-p8/live/playback/8201-assembly/index.html)
- [Assembly success GIF](../evidence/embodied-p8/live/playback/8202-assembly/execution.gif) · [player](../evidence/embodied-p8/live/playback/8202-assembly/index.html)
- [Handoff physical failure GIF](../evidence/embodied-p8/live/playback/8201-handoff/execution.gif) · [player](../evidence/embodied-p8/live/playback/8201-handoff/index.html)
- [Collaborative stacking success GIF](../evidence/embodied-p8/live/playback/8202-team_stack/execution.gif) · [player](../evidence/embodied-p8/live/playback/8202-team_stack/index.html)

Players use pinned OpenIndustries `913e87c1904422943eefc66c38aff8325384f48b`. GIF frames apply recorded poses, with timestamps/revisions in `gif-frames.json`. Download HTML and open locally; no provider requests or resimulation are used.

## Verification

Locked native/agent builds; 16 Goose unit tests; two native offline provider contracts including handoff; budget-monitor regression checks; 4 development and 20 holdout native replays. [Check results](../evidence/embodied-p8/live/checks.json). Frozen inputs/executables and recording hashes were audited; evidence was credential-scanned and large raw logs losslessly gzip-compressed.
