# P8 physical generalization benchmark

The P8 suite uses the existing XYZ gantry and native FormaRust MuJoCo service. Its
scripted reference has access to the private task rubric, measured coordinates
and joint conventions. It tests physical feasibility. Only a separately recorded
Goose run measures autonomous performance. Do not pool these results with the
SO-101 placement benchmark in #73.

| Family | Required evidence |
| --- | --- |
| Selection | Transport the named color and keep the other block within 3 mm of its initial position. |
| Counterweight | Use one of two blocks of equal size and different mass to load a plate with 0.40–0.60 N. Measure support force after withdrawal. |
| Assembly | Stack the two free blocks in the requested order at the destination. Require contact between the blocks and support from the floor. |
| Handoff | One role stages the requested part at yellow. A second role observes the shared scene and transfers that part to green. Score each leg separately. |
| Team stack | Combine assembly and handoff. The sender places the base and the receiver adds the top. This composition occurs only in the holdout split. |

Development uses seed 8100 with the first four families. Holdout uses 8201
and 8202 with all five. Within a seed the families share layout parameters
to isolate changes in the objective. Seeds vary IDs, part order, positions,
requested colors and weight assignment. These public fixtures provide a small
regression set. They cannot establish generalization to unobserved hardware
or protect against training on published cases.

The weight is a passive tool. The stack is a gravity-supported assembly.
Coordination is sequential on one machine. Two Goose conversations share
one physical process, action history, deadline and allocation. The receiver
gets its own objective and must observe before acting. Neither role receives
the private rubric, scripted commands, or the other conversation.

## Run

Use the build and dynamic library setup in the Linux native job in
[goose-spike.yml](../.github/workflows/goose-spike.yml) with MuJoCo 4.1.0.
Choose unused output directories. Run from the repository root.

```sh
cargo build --locked --release -p forma-service --features mujoco
python scripts/run-embodied-p8.py target/release/forma-service /tmp/p8-dev --split development
python scripts/run-embodied-p8.py target/release/forma-service /tmp/p8-test --split holdout
```

For an authorized live comparison, set OPENAI_API_KEY and a positive
P8_USD_PER_CASE in the environment. The existing GPT-5.5 monitor checks the
estimated allocation between requests. A final request can exceed it. The
holdout command starts up to ten paid sessions including both roles where
applicable. CI only runs the scripted reference and offline provider contracts.

```sh
cargo build --locked --manifest-path spikes/goose/Cargo.toml --bin live_reasoning
FORMA_REASONING_MODEL=gpt-5.5 python scripts/run-embodied-p8.py \
  target/release/forma-service /tmp/p8-paired --split holdout \
  --agent spikes/goose/target/debug/live_reasoning --usd-per-case "${P8_USD_PER_CASE:?}"
```

Each row in summary.json includes the case, policy, configuration digest,
evaluation and replay result when available. Failures remain in the denominator.
Compare policies by seed and family. Session files are gzip-compressed JSON.
The native replay checks all recorded commands and observations on a fresh
fixture. The placement evaluator requires a 35 mm lift, half a second of
bilateral retention, release and half a second of rest. The P8 checks add
support forces and 50 mm of tool clearance during the final dwell. A replay
can match even if the physical objective failed. Both must pass.
