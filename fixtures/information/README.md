# P2.3 — Is the goal impossible or does the agent need a reading?

The hybrid [completed 30 solvable orders](results.csv), stopped immediately after 15 irreparable readings and rejected three missing-part controls without motion or inference. These are distinct outcomes. An impossible order is never credited as a completed build.

| World | Completed | Stopped on reading | Stopped before motion | Model calls |
| --- | ---: | ---: | ---: | ---: |
| [Guide repair](repair) | 10/10 | 5/5 | 1/1 | 25 |
| [Returns sorting](sorting) | 10/10 | 5/5 | 1/1 | 0 |
| [Rail survey](survey) | 10/10 | 5/5 | 1/1 | 0 |

All 45 stocked trials began with a missing-information decision. Actions and applicable prompt fingerprints through the first inspection matched across all 15 triplets. The survey released its bolt before sighting in every stocked trial. Repair seed 1 spent a redundant stroke on the second gauge after the first reading. There were 111 strokes and 330 native commands replayed without inference.

All 3,860 model tokens were used in repair. In sorting and surveying the filter left only one move at each decision. The experiment demonstrates the value of explicit inspection capabilities and search in these guided cells. It does not establish an advantage from LLM ranking or generalization to undeclared sources of information.

## What changed since P2.2

In the [P2.2 factory](../uncertainty/factory), the hybrid saw no route through the ungraded shoe and never initiated inspection. The new public contract names the operations that can produce a reading, the existing lot they classify and the **set** of possible labels. It contains no actual reading, probabilities, path, case name or success flag. This is a richer observation interface. The agent cannot infer that an unadvertised sensor exists.

A separate regression on the original factory advertised both jaw presses as inspection triggers for the ungraded shoe with registered and offset readings. The hybrid completed both paths, including the 8 mm correction, and stopped before motion with the north jaw absent. These three development checks are excluded from the sealed results.

The [policy](../../scripts/information_policy.py) distinguishes four cases.

1. **Known route.** If the current inventory admits a solution without a probe within budget, use the frozen P2.2 hybrid on that catalog.
2. **Missing information.** Search the reachable pre-inspection states, including prerequisites. For each probe, try each public label on the same lot and search the resulting graph. Prefer keeping the most outcomes solvable within budget, then learning sooner and minimizing the longest remaining viable plan. Qwen chooses among tied next actions. Replan after every verified action.
3. **Impossible.** If no reachable state can complete the order under any available reading, stop. The claim is limited to the declared capabilities and inventory. The same test applies after the one-shot observation has resolved.
4. **Exhausted.** A longer route exists but needs more than the remaining actions. Exceeding the search cap invalidates the trial separately.

Each search allows 256 distinct inventories. Orders have single-unit resources, at most 24 operations, one pending inspection with 2–8 possible labels, eight actions and at most eight model calls. The agent sees opaque handles. The local model receives short aliases and chooses a letter only when the filtered menu has multiple options. No agent receives the scenario or the evaluator's witness paths.

## Physical and experimental boundaries

[Policy and schedule freeze](https://github.com/Mapped-Assembly/FormaRust/commit/2e1cf3406d09747820ca8a548d2b543627cfb04b) preceded independent design. Three AI authors worked in separate contexts with a common interface and different design briefs. [Commitments](https://github.com/Mapped-Assembly/FormaRust/commit/8925ebf7645d402c522d2008b2e1543cc8db4bc2) bind all catalogs, MJCF and reading schedules before model evaluation.

- The [rail survey](survey) requires releasing the telescope before sighting. Committing the key too early can strand the order.
- The [returns sorter](sorting) can validate or cancel a dispatch pass. The tag determines the destination or rules out dispatch.
- The [repair station](repair) has two usable gauges. Only the first reading classifies the fork. A fractured fork cannot be repaired.

FormaRust drives the MuJoCo actuators and verifies contact, position, dwell and release. The evaluator supplies the hidden classification only after a qualifying stroke retracts. The reading represents external inspection data. Neither optics nor defect detection is simulated. The body remains in the lot through reclassification.

Each cell has five shuffled catalog trials with three matched readings apiece, including two feasible readings and one irreparable case. The geometry stays fixed. One additional control removes a mandatory body while leaving the inspection mechanism operable. A separate enumeration tests whether any path succeeds for that reading. Identical first choices across a triplet are expected because the actual outcome remains private. Each trial has fresh inventory, model context and native state. Workers retain the weight mapping. Timings include startup and native replay, with concurrent workers.

## Reproduction

Use the [native setup](../../docs/physical-sandboxes.md) and [local model setup](../teams/README.md) with the Qwen2.5-1.5B-Instruct Q4_K_M fingerprint in [freeze.json](freeze.json). Use fresh paths from the repository root.

```sh
python scripts/test_information.py
python scripts/run_uncertainty.py /tmp/info-check --information --preflight
python scripts/run_uncertainty.py /tmp/info --information --gguf "$GGUF" --jobs 2
python scripts/run_uncertainty.py /tmp/info --information --audit --csv /tmp/info.csv
```

CI runs the contract tests and native preflight without weights. Offline audit uses the full recorded directory and no model. It reconstructs each decision, timing of the reading, inventory changes, physical commands and recorded goal status. Omitting the information flag retains the original P2.2 protocol.
