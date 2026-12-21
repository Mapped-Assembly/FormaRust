# P2.6 — When should a machine be checked again?

The [frozen policy and schedule](https://github.com/Mapped-Assembly/FormaRust/commit/1fbd4122aa8a6ea18b31d72e4bc36295bda533e1) replace P2.5's explicit arming transition with a stream of jobs. A hidden change can occur before any job. The agent receives the current motion objective, whether a full stroke is required, and physical feedback. It never sees the schedule, cell name, binding table, remaining jobs or a fault flag.

| Policy | Low-force jobs | Final presses | Perfect streams | Extra probes |
| --- | ---: | ---: | ---: | ---: |
| Adaptive | 75/84 | 18/21 | 9/21 | 36 |
| Always | 84/84 | 21/21 | 21/21 | 130 |
| Cache | 57/84 | 6/21 | 6/21 | 0 |

Adaptive checking saved 94 probes (72%) compared with checking every job. It missed nine low-force jobs but recovered for the final press in all nine streams with early, middle or repeated changes. Its three wrong final presses occurred when a hidden change followed recent evidence. In all three matched cases with older evidence it probed and recovered. Evidence age controlled the decision to inspect. It did not predict when changes actually happened.

Checking every job was the only strategy that avoided every error. The [trial measurements](results.csv) cover 63 native sessions and 1,466 replayed commands. Extra probes exclude the three common calibration strokes in each session.

## What the comparison measures

Each of the [three P2.5 layouts](../commitment) has seven streams. Each stream runs on three separate native machines with identical initial calibration. Qwen2.5-1.5B-Instruct Q4_K_M ranks the first two calibration probes per layout. The last control follows by elimination. Recorded choices are reused for the other runs, with physical calibration repeated and checked in every session. This gives six live model calls. All controls are sampled, so the model affects calibration order only. The decision to spend an extra probe comes from the frozen Python policy.

Four low-force jobs precede a single full press. Each low-force job calls for a specific pair of motions on a passive part and the shared slide. A wrong job counts as a miss even if later jobs recover. A probe uses the same short stroke but earns no job credit. The full press must reach both positions, move the correct marker through measured contact and leave at least 4 mm of marker displacement after release. FormaRust executes and replays the native MuJoCo commands.

| Policy | How it uses evidence |
| --- | --- |
| Adaptive | Reuse learned effects for low-force jobs. On contradictory motion discard the old bindings, retain the observed effect and explore missing ones. Before a full press also check if a contradiction has occurred or at least two other strokes have elapsed since the matching observation. |
| Always | Check before each job, update from observations and search again on mismatch. |
| Cache | Keep the original calibration throughout, even when measured motion disagrees. |

The threshold counts intervening physical strokes. It was chosen before the runs. An unknown mapping permits at most one probe per control per job. Every mode gets only one production attempt per job.

## Matched disturbances

The [suite](suite.json) cyclically reassigns dispatch handles between jobs. The mapping stays fixed within a job, including its optional checks. The disturbance changes software routing. No engine reset or scripted body movement occurs.

- Stable, early, middle, twice and blind request A, B, A, B and then full A. Early changes before job 1, middle before job 3, twice before jobs 2 and 4, and blind before job 5.
- Older and older-blind request A, B, B, B and then full A. Only older-blind changes the mapping, before job 5.
- Each stable and blind pair must have identical physical histories through the fourth job and the same first decision on job 5. The offline audit checks both pairs on every layout and policy.

These are fixed stress tests on reused machines. The frequency of changes is a design choice. Success rates describe this suite only. A silent change after the most recent observation cannot be inferred from the previous trace alone. The experiment also assumes reversible low-force strokes, known stroke limits and stable wiring during an inspection and its following job.

## Reproduce

Use the [native setup](../../docs/physical-sandboxes.md) and [local weights](../teams/README.md) from P2.4. Use new output directories for collection.

```sh
FORMA_TRANSFER_BINARY=target/release/forma-service python scripts/test_change.py
python scripts/run_change.py /tmp/bench26 --gguf "$GGUF" --jobs 4
python scripts/run_change.py /tmp/bench26 --audit
python scripts/run_change.py /tmp/fixed26 --first
```

The optional fixed-order run uses no model. Offline audit needs the complete archive and no weights. It reconstructs the packages, commands, decisions, motion checks and scores from the recorded sessions. In the CSV, mismatch jobs are one-based and refer to discrepancies measured on short strokes, including checks. The cache arm logs discrepancies but ignores them. A perfect stream requires every low-force job and the final press to succeed.
