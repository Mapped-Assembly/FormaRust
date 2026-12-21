# P5 — seeded SO-101 physical container benchmark

Tracks #52 and follows merged #58. #59 separately tracks inference cost/context.
No changes to the Goose agent's task logic, model, runtime physics or physical
guard thresholds are required by this benchmark.

## Benchmark design

The predeclared seeds 5101–5112 comprise four baseline layouts, four varied
payloads, two obstacle layouts and two rotated-payload grasp challenges.
Every case has two movable distractors and a collision-enabled open-top
container with a real floor and four walls. Object color, ID, dimensions,
mass, orientation and initial/target position vary independently of inference.
The agent sees the ordinary scoped observations, capabilities and objective
text only. The host-authored scenario and scoring contract are not supplied
to its prompt. "Grasp recovery" is a challenge category, not a promise that
a failure or recovery will occur.

The positions are candidate reachable layouts based on P3/P4 workspace
experience, **not yet verified feasible**. Before paid trials, use a separate
credential-free canonical reference client to establish actual reachability,
grasp, clearance, containment and release for all twelve seeds. Do not give
that client or its waypoints to the agent. Retain failed feasibility attempts;
if any layouts must be revised, version and preregister the entire final suite
before inference, with original manifests and reasons preserved. Never
discard or replace a seed after seeing autonomous results.

## Reproduce

From a clean checkout, prepare the pinned Menagerie source as in
docs/embodied-manipulation.md and build the P4 native binaries.

```sh
cargo build --locked -p forma-service --features mujoco
cargo build --locked --manifest-path spikes/goose/Cargo.toml --bin live_reasoning
python scripts/run-embodied-p5.py SOURCE target/debug/forma-service \
  spikes/goose/target/debug/live_reasoning /tmp/p5-preflight --prepare-only
```

The preflight command authors and compiles fixtures using Python MuJoCo for
metadata only. It does not itself certify physical feasibility. The native
reference verification is still a validation gate.

After physical preflight, use the authorized local provider environment:

```sh
python scripts/run-embodied-p5.py SOURCE target/debug/forma-service \
  spikes/goose/target/debug/live_reasoning /tmp/p5-live --allow-live-inference \
  --allocation-usd 25 --prepared-suite /tmp/p5-preflight \
  --feasibility /tmp/p5-feasibility
```

A single-seed smoke test can be run with --seed 5101 in a separate directory;
it does not substitute for the complete suite. Keep every smoke attempt and
all full-suite results. Each session inherits P4 limits, but a hard dollar
cap is not implemented. Obtain an explicit spending allocation from the
operator before running the suite; #59 tracks stricter cost/context controls.

The runner requires matching frozen fixture hashes and successful per-seed
feasibility evaluations/provenance before inference. It runs sequentially,
reserves $1 for in-flight/unreported usage, and allocates remaining funds across
remaining seeds. It estimates GPT-5.5 usage using published standard prices
($5 input, $0.50 cached input, $30 output per million tokens; documented
long-context multipliers apply). At a trial's monitored allocation it sends
Ctrl-C and retains partial evidence. Unreported in-flight usage blocks subsequent
trials. This monitor cannot guarantee a billing cap or account for undisclosed
provider-side charges.

`scripts/verify-embodied-p5-feasibility.py` is a separate credential-free
reference client, never included in agent context. Run it against the prepared
suite; optional `--seed` and `--align-yaw` parameters allow isolated reference
diagnostics without changing fixtures. Preserve each attempt in a new directory.
The original 12 fixtures were all feasible: the 70 mm reference transport passed
11, and the rotated 5111 payload passed with wrist alignment. No fixture
revisions were necessary. All earlier reference failures are retained.

For reproduction, run the reference on all seeds into a new directory, then
run seed 5111 into a separate attempt directory with `--seed 5111 --align-yaw 1`.
Assemble `/tmp/p5-feasibility/<seed>/` from the successful attempts, including
`evaluation.json` and `provenance.json`; keep the original attempt directories.
The paid runner verifies those provenance hashes against the prepared suite.

## Scoring

The independent P4 evaluator is extended with a declarative container goal.
It requires an actual grasp and sampled bilateral retention during lift,
release, final low linear/angular velocity and at least 0.5 s of sampled
settling. It additionally checks all eight corners of the oriented box are
within the bin interior (via projected extents), below the rim and above
the floor within tolerance; measured positive payload/floor contact;
TCP clearance; and no significant sampled distractor displacement.
TCP clearance is a proxy, not a certificate of whole-gripper clearance.
Unknown observations do not earn credit. No agent self-report is scored.

Each seed has a scenario, hidden goal, natural-language objective, fixture
hashes, subprocess statuses, session journal, evaluation and replay report.
Report planned vs attempted vs completed; no exclusion of faults, timeouts,
missing evidence, preparation errors or replay mismatch. Report physical
success separately from replay success and give confidence intervals
for the small sample. Distinguish failed-grasp recovery attempts from
successful recovery. Report actual model requests/tokens, wall time and
cost when available; render measured-state GIFs using the P3/P4 renderer
with scope IDs generalized if needed.

## Acceptance gates

- Verify all candidate fixtures and canonical physical feasibility without LLM.
- Test evaluator against valid placement, outside/over-rim, missing support,
  tilted/intersecting box, disturbed distractor and missing-sample negatives.
- Run all 12 seeds with the unchanged generic Goose session and no hidden
  solutions or task-specific policies. Preserve every attempt.
- Verify independent evaluation and replay; demonstrate at least one
  feedback-driven recovery attempt, separately report whether it succeeds.
- Run existing core/native/WASM/Goose regressions; do not relax guard limits.
- Keep draft until evidence is reviewed. No arbitrary success threshold:
  P5 establishes the baseline, not a reliability guarantee.

Validation artifacts and frozen-suite hashes are published under
`evidence/embodied-p5/`. Physical success, replay success and recovery are reported
separately; successful reference execution is not evidence of autonomous success.
