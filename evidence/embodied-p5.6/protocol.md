# P5.6 — autonomous embodied agent benchmark protocol

Status at preregistration: preparation; operator approved USD 15 total for both
experiments. No P5.6 inference had run at that point.

This is the preregistered protocol; subsequent execution status is reported in
the results. After A/5101's monitor interruption, the operator explicitly approved
a USD 2 reserve for its one missing usage record within the same USD 15 total,
and continuation of the other 23 seeds without rerunning A/5101. See
`continuation-approval.json`. New usage gaps still stop execution.

A/5102 subsequently reached its allocation during an in-flight request. The
operator then approved a second USD 2 reserve (USD 4 total, still inside USD 15)
and a host-only between-request allocation gate for the 22 unattempted seeds.
Neither A/5101 nor A/5102 is retried. This execution-method amendment and its
comparison limitation are retained in `continuation-2-approval.json`.

## Source and experimental design

- Starting source: dev `4c8cf8b`, including merged PRs #69 and #70.
- Branch: `feat/embodied-p5.6`; eventual draft PR targets `dev`.
- Model: GPT-5.5 through the existing Goose integration and locally configured
  credentials. Never persist credentials in evidence.
- Each experiment uses all twelve original seeds, 5101–5112, once in its primary
  autonomous cohort. Preserve additional attempts separately, with reasons;
  never substitute a retry for a primary failure.
- A: byte-exact restored original frozen P5 fixtures, using the merged generic
  Goose agent's trajectory planning and replanning tools.
- B: the same fixtures with only configuration-pinned V3 regulated closure and
  persistent holding added using `prepare-regulated-closure.py`. Use the
  previously selected `hold-2n` policy, not a policy selected on P5.6 outcomes.
  Closure: maximum force 15 N, approach fraction 0.4, unload fraction 1.0,
  penetration warning fraction 0.65. Hold: minimum 2 N, translation warning/loss
  2/8 mm, rotation warning/loss 10/30 degrees, loss dwell 0.1 s; reference body
  comes from the first body of the package-declared first jaw group.
- Preserve geometry, layouts, physical limits, actuator limits, solver settings,
  timestep, objective, hidden scoring contract and existing agent session limits.
- Agent actions must be chosen from observations and authorized tools. No seed
  identifiers, reference solutions, hidden goals, waypoints or reference
  trajectories are supplied to inference.

## Gates before inference

1. Restore original fixtures and verify their frozen hashes, including assets.
2. Derive B and audit all differences against the policy-only allowlist.
3. Independently establish complete physical feasibility of B on the current
   native Rust/MuJoCo runtime. Preserve failed reference attempts. Existing
   closure/lift V3 evidence alone does not establish full-task feasibility.
4. Independently evaluate and deterministically replay every new recorded
   reference session, including failures. Reference programs remain isolated
   from agent input.
5. Freeze suite hashes, runtime/agent hashes, source revision and policy before
   paid runs.
6. Obtain explicit operator approval of the inference allocation.

## Approved budget

Approved monitored allocation: USD 15 total across both experiments, following
the operator's explicit "do it" response to the revised USD 15 proposal.
Initially allocate USD 7.50 to each experiment; unused A funds may fund B within
the same total. No additional allocation or paid retry is authorized.
The original baseline reported USD 5.6555 for twelve trials; this is historical
usage, not a prediction of planning-enabled cost. Use the existing sequential
cost monitor, reserve for unreported/in-flight usage, and stop further requests
when spending is uncertain. The monitor is not a hard provider billing cap.
Verify applicable GPT-5.5 pricing before execution. Record actual reported input,
cached-input and output tokens and distinguish estimated cost from billed cost.

## Evidence and reporting

All new evidence belongs under `evidence/embodied-p5.6/`. Preserve the original
benchmark evidence unchanged. Record each preparation/reference/live attempt,
stdout/stderr, journals, subprocess exit status, timings and provenance.
Evaluate and replay each recorded session with the existing independent scripts;
retain partial/missing-session failures explicitly rather than dropping them.

Report strict autonomous success and physical-only success separately, with a
fixed denominator of twelve per experiment and small-sample uncertainty.
Preserve the original evaluator and protocol requirements. Report replay outcome
separately; do not upgrade a physical or protocol failure based on replay.
Compare every seed with the original strict 1/12 baseline (5103 succeeded;
5112 passed physical criteria only).

Report collisions and physical guards separately from controller failures;
grasp establishment, retained lift, measured slip/loss and feedback-driven
recovery; planner calls, plans found, executed steps and successful replanning.
Distinguish routine repeated planning from recovery after observed failure and
action completion from whole-task success. Unknown telemetry earns no credit.

Include token consumption, estimated inference cost, execution time and GIFs
rendered from recorded simulation states for representative successes and
failures. Document limitations and recommended next steps in a draft PR to dev.
Do not merge automatically.
