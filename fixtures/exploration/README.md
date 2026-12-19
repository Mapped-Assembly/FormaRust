# P2.4 — Discover what the controls move

Both strategies completed all 18 ordered tasks. Each also stopped unresolved on all three reversed targets without attempting a full stroke. Across 42 sessions, the native runs replayed 526 commands. The hybrid used 42 model calls and 6,220 tokens.

| Machine | Qwen first hits | Fixed first hits | Qwen probes | Fixed probes |
| --- | ---: | ---: | ---: | ---: |
| Dubbing console | 6/6 | 2/6 | 15 | 16 |
| Exposure mask | 3/6 | 2/6 | 16 | 16 |
| Travel gauge | 1/6 | 2/6 | 16 | 16 |
| Total | 10/18 | 6/18 | 47 | 48 |

A first hit means the first probe moved the first requested part. Counts exclude reversed targets. Qwen saved just one probe overall and performed worse on the gauge for first hits. These results support learning from feedback, with little evidence of an efficiency advantage from model ranking. See the [hybrid trials](results.csv) and [fixed-order trials](baseline.csv).

## The experiment

The P2.3 agent knew the inspection triggers and possible readings. Here it gets three anonymous control handles with tool center positions, three anonymous part positions and an ordered list of target positions. The private controller knows each drive, stroke range and contact guards. The agent gets no control-to-part mapping, motion direction, outcome menu, named inspection, scene path or evaluator hint.

The [policy and budget](https://github.com/Mapped-Assembly/FormaRust/commit/6aeb1637302bef2b4fb8c48590341ef5b250cc87) were frozen before three AI authors worked independently from a common mechanical contract. The [commitments](https://github.com/Mapped-Assembly/FormaRust/commit/ce2b1794484573941c971c2cc81414f9252deaea) bind the original MJCF, actuator descriptions and ordered goals before inference. The cells are a [dubbing console](console), an [exposure mask](gates) and a [travel gauge](testing).

Every cold start permutes the three control handles. Each cell has six assignments of the same geometry. A successful run must reach three sequential targets, with a full release between them. The last target repeats the first. Only the evaluator checks this task shape. The agent reads the requested targets one at a time and has no branch on domain or sequence.

1. If no measured response matches the next target, Qwen2.5-1.5B-Instruct Q4_K_M chooses an untried tool from the geometry. One remaining tool needs no inference. A short command makes physical contact, moves a spring-loaded part and retracts.
2. The agent compares before, loaded and released positions. It records a control, object, dominant axis and sign only for a single unambiguous response. Movement below the 0.5 mm threshold supplies no evidence. Failure to recover aborts the trial. Experiments do not reset the simulator.
3. The agent uses a full stroke only after a matching observation. FormaRust and MuJoCo check tool and stop contact, position, 0.5 s dwell, withdrawal and recovery. The evaluator also checks the requested target and the positions of the other parts. A repeated target can reuse evidence without probing again.
4. The reversed control asks for the first part to move equally far in the opposite direction. Success requires trying all three controls, making no full stroke and returning **unresolved**. This indicates that the observed repertoire has no match. It does not prove that the target is impossible in another setup.

Each trial allows six probe or work cycles and two model calls. It starts a new native service and empty effect history. Worker processes retain a weight mapping and reset model context. Wall times include replay and occasional model initialization. The first-untested baseline uses identical observation and execution logic with alphabetical probe selection. It tests the value of model ranking. Tests also swap measured responses while keeping geometry identical and mask motion entirely.

## Scope

These are three independently designed instances of the same guided mechanics. The built-in controller supplies a reversible test stroke and a bounded full stroke. The learned effect is local to one session. The test assumes that the direction of small motion predicts full travel. It does not cover discovering safe ranges from scratch, interacting actuators, irreversible experiments or transfer of memory between worlds.

## Reproduce

Use the [native setup](../../docs/physical-sandboxes.md) and [local weights](../teams/README.md) matching [freeze.json](freeze.json). Run from the repository root with new output directories.

```sh
FORMA_TRANSFER_BINARY=target/release/forma-service python scripts/test_exploration.py
python scripts/run_exploration.py /tmp/check24 --preflight
python scripts/run_exploration.py /tmp/first24 --first
python scripts/run_exploration.py /tmp/bench24 --gguf "$GGUF" --jobs 2
python scripts/run_exploration.py /tmp/first24 --audit
python scripts/run_exploration.py /tmp/bench24 --audit
```

Preflight exercises a normal and reversed task per cell without downloading a model. Live modes replay the native commands. Offline audit regenerates the machine packages and reconstructs the decisions from archived observations and receipts. Use the complete trial directories for audit. CSV columns list probe and work handles separately, while the compressed session retains their interleaved order.
