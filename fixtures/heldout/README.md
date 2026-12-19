# P2 frozen production challenge

The agent completed 4 of 6 stocked trials. It failed both freight trials. The three additional missing-input controls all stopped without claiming completion. See [the full measurements](results.json) for calls, tokens, simulated completion times, wall times, outage receipts and action sequences.

| Challenge | Seed 0 | Seed 1 | First legal baseline | Missing input |
| --- | --- | --- | --- | --- |
| [Drain crossing](one) | Complete | Complete | 1/2 | Cover |
| [Transfer square](two) | Stranded | Stranded | 1/2 | Gauge bar |
| [Corner press](three) | Complete | Complete | 1/2 | East guide |

In freight, the bar is both cargo and the stop needed to position the other loads. The agent dispatched it before parking the parcel in both orders. The native feasibility tests demonstrate a surviving route that dispatches the bar last. A dead end is an unfinished order with no ready action. A failed contact check, timeout, missing replay or exhausted inference budget fails validation instead of counting as a strategic dead end.

## Protocol

1. [Freeze the agent](https://github.com/Mapped-Assembly/FormaRust/commit/05f2e3497a57779ba9d77dd61abba2738b988d46) from merged #152, including code fingerprints, Qwen2.5-1.5B-Instruct Q4_K_M weights, two seeds and eight calls per cold start.
2. Three separate AI authors worked without the agent source or each other's files, using a shared physical schema. The evaluator requested distinct tasks, checked feasible and stranded paths and changed the construction omission from the gauge to the cover to keep an executable action. The press was revised during design. [Publish input hashes](https://github.com/Mapped-Assembly/FormaRust/commit/97e0a1de6f2af6322990312eb8b92db19bd616ad) before querying the frozen model.
3. Start a fresh process and MuJoCo session for each trial. Change opaque handles and reverse catalog order across seeds. Remove a declared capability after the first verified stroke and withdrawal. The outage is a scheduler interlock. Physical equipment remains present. The model receives the revised public catalog at its next decision, with no advance notice, case labels or evaluator hints.
4. Run a separate seed 1 control with an opening body and its stock entry removed. Audit decisions, opening worlds, active catalog, physical contact and release, stock and body provenance. All 57 native commands across nine trials replayed without additional inference. Ten of 20 model calls had multiple legal options. Total usage was 3,144 tokens.

The first-legal baseline completed 3 of 6 stocked trials. This small sample cannot establish a general model advantage. Both catalog orders share geometry. Two worlds involve retaining a reusable tool. In the press, the unannounced outage can strand the agent based on its first choice, so success alone cannot establish foresight. These worlds are now public regression cases. A subsequent policy revision needs new held-out tasks for a fresh blind test.

## Reproduce

Use the [native setup](../../docs/physical-sandboxes.md) and [local model setup](../teams/README.md) from the repository root. Use new directories for live and preflight runs.

```sh
python scripts/run_heldout.py /tmp/paths --preflight
python scripts/run_heldout.py /tmp/heldout --gguf qwen2.5-1.5b-instruct-q4_k_m.gguf
python scripts/run_heldout.py /tmp/heldout --audit
```

Preflight exercises both witness paths and the first-legal baseline on each catalog order. It never passes a witness to the model. Live mode performs native replay. Offline audit checks saved receipts against the committed cells without loading weights or calling the service. CI uses preflight and contract tests only. The output path suffix encodes seed and omission bit.
