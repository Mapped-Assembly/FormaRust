# P2.1 — Can the order still be finished after this move?

Lookahead completed **6 of 6** stocked trials. The original P2 agent completed **3 of 6** on the same new worlds.

| World | [P2](baseline.json) | First legal | First viable | [P2.1](results.json) |
| --- | ---: | ---: | ---: | ---: |
| [Louver cassette](alpha) | 0/2 | 1/2 | 2/2 | 2/2 |
| [Sample mailer](bravo) | 2/2 | 2/2 | 2/2 | 2/2 |
| [Twin terminal cartridge](charlie) | 1/2 | 1/2 | 2/2 | 2/2 |

P2.1 filtered 11 dead-end candidates across stocked decisions. Six of 22 model calls had more than one viable option. All three missing-input controls stopped with zero strokes and zero calls. Across these nine runs, 65 native commands replayed without inference and live calls used 3,052 tokens.

The shared failure mode matters. All three independent authors used a removable reference surface. Keeping that surface available until the last dependent operation solves the main trap. The two seeds change opaque handles and catalog order on the same geometry. These are three related challenges with six stocked runs. The first viable choice matched the model on this set, so the experiment supports the value of the inventory filter. It gives no evidence of an extra gain from model ranking.

## How decisions work

1. [Freeze the planner](https://github.com/Mapped-Assembly/FormaRust/commit/a53278c2d9189bd20a9eceb4a12d614ae1caeb4b) on merged #153. Keep the original P2 files, Qwen2.5-1.5B-Instruct Q4_K_M weights, seeds and eight-call limit. Each trial starts in a new process.
2. For each ready operation, simulate consuming its inputs and retaining its tools. Breadth-first search checks whether **all** goals can coexist within the remaining calls. A duplicate lot is invalid. Search is limited to 24 operations and 256 distinct inventories per search. Exceeding the state cap raises an error. A null remaining distance means no solution within budget.
3. For each viable successor, repeat the check with each visible capability removed in turn. Give the model the shortest remaining length and number of survivable losses. It picks one viable operation, even when only one remains. With no viable move the planner stops before inference. The search uses public single-unit dependencies. It does not simulate future contacts or inspect hidden events.
4. FormaRust and MuJoCo execute each press and withdrawal, checking contact, dwell, position and release. After one verified operation the scheduler disables a capability. The equipment remains in place. Replan from the updated catalog and verified lots. The offline audit reconstructs the estimates and model requests, checks the action receipts and traces bodies into final lots.

## Experimental controls

Three separate AI authors received a common physical contract and distinct domains without policy access or each other's designs. Before sealing, the evaluator increased damping, panel density and ram mass on the cassette after a native dwell timeout. [World commitments](https://github.com/Mapped-Assembly/FormaRust/commit/82ea530f0ddcd4404fb40b30de52532375515099) cover each catalog, MJCF and outage/omission file before inference. CI exercises successful and stranded physical witnesses plus first-legal and first-viable decisions without weights. A separate seed 1 control removes an opening body and its stock entry.

On the [original P2 worlds](../heldout), [lookahead](regression.json) completed 5/6 versus the original 4/6. It kept the gauge bar until both loads were parked in both freight trials. Corner press seed 1 regressed. The north stroke was viable when chosen, then the upper press failed and left no continuation. The hypothetical loss count cannot identify which machine will fail. These cases were used during development and are reported separately.

## Reproduce

Use the [native setup](../../docs/physical-sandboxes.md) and [local model setup](../teams/README.md) from the repository root. Set GGUF to the frozen weights and use new output directories.

```sh
python scripts/run_heldout.py /tmp/p21-check --suite p21 --preflight
for suite in baseline p21 regression; do
  python scripts/run_heldout.py "/tmp/$suite" --suite "$suite" --gguf "$GGUF"
  python scripts/run_heldout.py "/tmp/$suite" --suite "$suite" --audit
done
```

The default suite remains P2. Live runs include native replay. Offline audit needs the full run directory and no model. Wall times include startup and may reflect concurrent trials. One interrupted regression worker was restarted in a fresh process. Each summary includes only the completed evaluation for each trial.
