# P1.13 public production trials

One local model and the existing P1.12 production policy run in three uncontested cells. The runner starts a fresh Python process, model context and native FormaRust/MuJoCo session for every trial. Each gets eight calls, the same constrained decoder and the same prompt template. The model sees opaque resource and machine aliases, inventory, dependencies and eligible actions. Only the evaluator reads case labels, omission instructions and displacement thresholds.

| Cell | Physical acceptance | Missing input |
| --- | --- | --- |
| [Construction](../fixtures/assembly) | Seat and lock both side frames, insert the roof and sustain the jack load | Roof |
| [Freight](../fixtures/freight) | Push two free 500 g crates at least 215 mm to separate stops and retract both pushers with the deck supporting the loads | Second crate |
| [Manufacturing](../fixtures/manufacturing) | Seat two captive pins at least 44 mm into a common plate, withdraw the presses and measure simultaneous reactions under a separate gauge | Second pin |

The pins use guided slide joints with friction loss. This models insertion resistance and seating, without material deformation or a calibrated interference fit. The dock trial covers a transfer to stops. Neither cell claims the entire legacy freight or bracket order. Construction uses the fixed-station rigid shelter. These public tasks test transfer of the producer alone. Opponents, shared memory and sealed evaluation remain separate experiments.

## Reproduce

Build the native service and configure the MuJoCo shared library as described in [physical sandboxes](physical-sandboxes.md). Use Python 3.11+ and the [P1.9 GGUF setup](../fixtures/teams/README.md). From the repository root, choose a new output directory.

```sh
python scripts/run_transfer.py /tmp/transfer --gguf qwen2.5-1.5b-instruct-q4_k_m.gguf
python scripts/run_transfer.py /tmp/transfer --audit
```

The [manifest](../fixtures/production/trials.json) lists cells relative to the fixtures directory. Seeds 0 and 1 rename handles and reverse the operation catalog. They do not randomize geometry. Each third trial repeats seed 1 with an opening body removed from MJCF and inventory. The original goal and logical operations remain. The compiler skips physical guards whose required parts cannot be supplied. A negative control passes only when the goal remains unmet, no relevant operation is ready, the runner reports that precise failure and native replay succeeds.

Each output folder uses the manifest index, seed and omission bit. It contains the opening world, compiled package, report, compressed session and elapsed wall time including model load and replay. The summary records the weight fingerprint, model usage, decisions with alternatives, command counts and outcome. Each live run uses a fresh engine to replay native commands without inference. The separate offline audit compares archived worlds with the manifest and reconstructs decisions, strokes, dwell observations, releases, final displacement and component identities using the recorded replay result. It needs neither a model nor the service binary.

The CI smoke test uses a deterministic test double that selects the first legal option. A successful run with this baseline means these tasks alone cannot demonstrate superior model reasoning. The host still filters unavailable work and supplies low-level execution. Cross-domain performance on unseen tasks requires held-out worlds, disturbances and stronger baselines.
