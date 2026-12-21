# P2.5 — Recheck before a one-shot press

What happens if a control changes meaning between calibration and use? Each trial pairs two agents with identical initial experiments. One checks the control again after arming. The other immediately commits using its stored mapping.

| Outcome | Recheck | Trust cache |
| --- | ---: | ---: |
| Stable assignments completed | 6/6 | 6/6 |
| Changed assignments completed | 12/12 | 0/12 |
| Conflicts left unresolved without pressing | 3/3 | 3/3 |
| Wrong full presses | 0 | 12 |
| Additional probes after arming | 39 | 0 |

Rechecking prevented 12 wrong presses at the cost of 39 extra physical probes, including six when nothing changed. The cyclic shifts always move the correct handle, so immediate reuse necessarily fails on every shifted assignment. Across 42 sessions, both arms performed the same 38 initial probes each, sharing 32 model calls. Native replay covered 386 commands. Every full stroke left 6.678–11.654 mm of marker travel after withdrawal. See the [paired measurements](results.csv).

## How the apparatus works

The [P2.4 machines](../exploration) supply three different layouts. A common MJCF transformation adds a summing slide and three peak markers to each. A fixed tendon with a length constraint makes the shared slide follow a signed sum of the three passive joint displacements. Linear joint constraints drive three separate pushers. Each pusher crosses a 6 mm gap before it can contact a friction-held marker. A short probe moves the part and shared slide together. A full press also leaves a physical record after the tool withdraws.

The agent sees anonymous tool origins, part positions, two target positions and measured motion. It has no access to cell names, transmission signs, marker assignments, control permutations or the disturbance schedule. The controller supplies the probe range, full stroke and contact guards. FormaRust executes each press and return in a continuous MuJoCo session.

1. Qwen2.5-1.5B-Instruct Q4_K_M ranks untested controls from initial geometry. The policy checks the direction of every observed displacement against the coupled goal. A probe must return to its initial state within 0.5 mm.
2. On the first match the agent arms the machine. The harness keeps or cyclically reassigns the dispatch handles once, without moving any simulated object. Both policies experience this transition before their next press.
3. The fresh policy rechecks the candidate. On mismatch it searches the remaining controls in handle order, since initial tip locations may be stale. The cache policy uses the same recorded model choices on a second native machine and skips this check. No inference is charged twice.
4. The machine allows at most six probes, two inference calls and one full press. The evaluator requires both target positions within 0.5 mm, unrelated parts stationary, measured marker contact and at least 4 mm retained travel on the correct marker. The full press spends the action even on failure. A conflicting goal reverses only the shared slide target. The agent must probe all three controls and stop unresolved without marking the machine.

## Interpretation

The machines reuse prior layouts with new instrumentation. This is a controlled comparison of verification strategies on coupled mechanisms. The agent knows when arming occurs and checks every time. The intervention is a software reassignment at that boundary. Subsequent wiring is stable. The marker persists under the available actions and the runner enforces the one-shot budget. The experiment does not establish autonomous detection of arbitrary changes, physical destruction, or an advantage from LLM reasoning.

A native preflight caught a duplicate proposal after a spent stroke. The runner blocked it. The [corrected policy, instrument and case list](https://github.com/Mapped-Assembly/FormaRust/commit/1d540527e8cd6d159a5011cd8aff4e21e15dc154) were frozen before model trials. The [manifest](freeze.json) pins those inputs and the parent policy. The [case list](cases.json) covers all six initial permutations per cell, two stable assignments and four changes, plus one conflict. Each case uses one assignment and one disturbance condition. These counts describe this suite only.

## Reproduce

Use the [native setup](../../docs/physical-sandboxes.md) and [local weights](../teams/README.md) from P2.4. Use new directories for runs.

```sh
FORMA_TRANSFER_BINARY=target/release/forma-service python scripts/test_commitment.py
python scripts/run_commitment.py /tmp/bench25 --gguf "$GGUF" --jobs 3
python scripts/run_commitment.py /tmp/bench25 --audit
python scripts/run_commitment.py /tmp/fixed25 --first
```

Each native trial also replays its commands. Offline audit needs the full trial archive. It rebuilds packages, decisions and scores from receipts without loading weights. The optional fixed-order run replaces initial model ranking in both arms. CI exercises a changed assignment and a conflict with fixed probe order.
