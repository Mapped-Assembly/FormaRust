# P9 decision checks and transfer trials

P9 changes the optional Goose agent and adds an offline benchmark. The canonical
Rust scheduler, physical limits and P8 scoring rules are unchanged. The [P8
baseline](embodied-p8-live-results.md) remains the latest live result.

## What changes at a decision

- The text-only provider receives the role objective and the conversation from
  a recent full observation exchange through the latest response. The cut keeps
  the snapshot request and response together, leaves at least four subsequent
  messages and validates the resulting conversation. Without a valid cut Goose
  gets the full conversation. The runtime retains the complete journal and
  original messages. Image sessions retain full context.
- A direct Cartesian request needs a matching completed trajectory preview at
  the same epoch and revision, with identical action, endpoint and optional
  direction. A later plan supersedes that preview. Incomplete or truncated
  contact data, predicted loss and failed previews cannot authorize dispatch.
  When contact changes were predicted, the model must acknowledge review on a
  later inference turn. This is an acknowledgement, not proof of understanding.
  The existing planned-step path still uses its own native authorization.
- A second closure after a grip attempt requires a completed non-grip gripper
  action and a fresh reading of unloaded jaws. Missing force information blocks
  closure. Rejections consume the attempt and observation, record the proposed
  command separately, and leave the physical state untouched. The model decides
  whether it can safely release and reposition.
- The native regression rejects an unchecked move and repeated squeeze, verifies
  unchanged observations, then releases, reobserves, grasps again, lifts and
  verifies bilateral contact after a 600 ms wait. This is a controlled test.

## Offline findings

[Archived decision checks](../evidence/embodied-p9/archived-decisions.json)
cover ten P8 sessions across 14 role conversations. Summing serialized Goose
conversation bytes at tool-response boundaries gives 73,324,374 before and
48,808,272 after selecting windows, a 33.4% reduction. This proxy excludes model
prompt and schema overhead. It cannot predict billed tokens or cache effects.
Older decisions may need to be rediscovered after a cut.

The policy would decline both recorded physical faults at event 61 of
8201-handoff and 8201-team_stack. It would also decline 22 other requests,
including 12 direct moves in the successful 8202 assembly. The analysis evaluates
each decision against its original history independently, granting archived
contact previews the benefit of later acknowledgement. It does not simulate
subsequent choices. Extra previews can increase tool use. A live paired P8
rerun is needed to measure the net effect.

[Transfer references](../evidence/embodied-p9/reference.json) passed all 12
cases with native replay. Seeds 9201 and 9202 exercise the five gantry
families. Cases 9301 and 9302 relocate the free part and bin from the pinned
5101 and 5102 SO-101 scenes. The arm uses the existing privileged P5 feasibility
controller and container evaluator. Gantry references use P8. These are new
layouts on known task families and demonstrate scripted feasibility only.

## Reproduce

Use the Linux native build in [goose-spike.yml](../.github/workflows/goose-spike.yml)
with Rust 1.95.0 and MuJoCo 3.3.7. Keep the library directory on LD_LIBRARY_PATH.
Run from the repository root with fresh output directories.

```sh
export FORMA_TEST_BINARY="$PWD/target/release/forma-service"
python scripts/check-embodied-p9.py /tmp/p9-analysis
python scripts/run-embodied-p9.py "$FORMA_TEST_BINARY" /tmp/p9-transfer
```

The optional live run requires OPENAI_API_KEY, FORMA_REASONING_MODEL=gpt-5.5
and an explicit allocation per case. Build the Goose binary from this branch.
Append `--agent spikes/goose/target/debug/live_reasoning --usd-per-case AMOUNT`
to the transfer command using a fresh output path. This starts up to 12 paid
sessions after the scripted references. The monitor checks between requests,
so the final request may exceed its allocation. CI makes no provider calls.

Each row starts pending and is marked running before dispatch. A missing final
observation leaves the final-state flag false and preserves the last measured
time, score and replay. A harness or replay error stops execution with remaining
rows pending. No automatic retries. Compare identical P8 fixtures separately
from the new transfer cohort. Run the historical audit on the frozen #78
checkout because it verifies source and binary hashes.
