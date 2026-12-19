# Run the embodied agent end to end

One command takes the agent through model-backed discovery, physical jobs, a control reassignment, a one-shot press, native replay and transfer to the next machine. It creates its own evidence directory. No previous benchmark archive is required.

## Run

Build the [native service](../../docs/physical-sandboxes.md#reproduce) with MuJoCo 4.1.0 and set the library path in the same shell. For local inference, install llama-cpp-python and set GGUF to the [Qwen2.5-1.5B-Instruct Q4_K_M weights](../teams/README.md). From the repository root, choose a new output path.

```sh
python scripts/run_e2e.py /tmp/forma-e2e --gguf "$GGUF"
```

To exercise the physical pipeline with fixed model replies, use `--preflight` instead of `--gguf "$GGUF"`. The manifest distinguishes both modes. To reconstruct decisions, scores and memory handoffs from the archived receipts without model weights or a simulator, run the following command.

```sh
python scripts/run_e2e.py /tmp/forma-e2e --audit
```

## What crosses the boundary

The agent starts cold on each machine. It then rotates through the same three machines in three orders. Each chain has its own versioned JSON file. A successful run adds a single count for the distance rank of the tool whose short stroke produced the requested coupled motion. The next session reads those counts from disk and tries the most frequent rank. With no preference, a tie or a failed first probe, the original discovery policy selects the next untested tool. Each session permits two model calls. A learned rank can propose a probe only.

Every run starts a fresh native service and empty local action history. The service measures positions and contact, including a marker that stays displaced after withdrawal. On the [middle disturbance stream](../change/suite.json) the control mapping changes before the third job. The [precision prices](../risk/prices.json) apply throughout. The agent has to complete four low-force jobs and one full press. Only a fully successful, replayed and audited run can add to memory. The command exits unsuccessfully if any jobs fail.

## Evidence

All nine sessions completed all five jobs, including the one-shot press after a hidden change. Native replay verified 248 commands. The [per-session results](results.csv) cover three rotations of one layout per machine.

| Previous machines | Jobs completed | Qwen calls | Calibration strokes | Later checks | Simulated seconds |
| --- | ---: | ---: | ---: | ---: | ---: |
| 0 | 15/15 | 5 | 6 | 18 | 47.315 |
| 1 | 15/15 | 0 | 3 | 20 | 46.131 |
| 2 | 15/15 | 0 | 3 | 20 | 46.131 |

All three machines rewarded the nearest tool. Memory removed the need for model inference on the six later runs. The physical saving was small. Three fewer calibration strokes led to two extra checks per group of three runs because fewer effects were known at the start of production. The second prior machine made no further difference.

The manifest records code fingerprints, model and binary digests. Each trial directory contains its machine package, compressed native receipts, timing and memory snapshot. In results.csv, step zero means cold. Prior counts earlier successful machines in that chain. The cost column uses synthetic machine costs, excluding model inference. Wall time includes collection and native replay. Offline audit checks archived evidence, without rerunning physics.

The [frozen runner](https://github.com/Mapped-Assembly/FormaRust/commit/407af4fad1dc9da2e7f03ee29c8816cd243ccb30) uses the existing console, mask and travel gauge. This is an integration check on familiar layouts, a single disturbance schedule and one small transferable heuristic. It does not establish blind generalization or complete the independent acceptance test for [#135](https://github.com/Mapped-Assembly/FormaRust/issues/135).
