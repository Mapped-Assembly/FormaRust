# P2.2 — Decisions before the outcome is known

The direct LLM completed the most stocked trials. Its advantage came from moving before the inspection result was known. The deterministic planner was strongest on the other two tasks.

| Stocked trials | LLM-only | Deterministic | Hybrid |
| --- | ---: | ---: | ---: |
| Pump base | 5/10 | 10/10 | 8/10 |
| Freight junction | 9/10 | 10/10 | 10/10 |
| Split datum fixture | 10/10 | 0/10 | 0/10 |
| Total | 24/30 | 20/30 | 18/30 |
| Model calls | 51 | 0 | 20 |
| Model tokens | 7,641 | 0 | 4,080 |

[All 99 trials](results.csv) include nine additional missing-input controls. None claimed completion. The controls added one direct model call and 160 tokens. All 645 native commands replayed without inference. Across 45 stocked pairs, the opening prompt hashes where applicable and the first moves or stops matched within each pair.

- In the factory, both search policies rejected every opening because inspection was the only way to supply the missing classification. They never reached the inspection. Either jaw was safe to press first. The direct policy completed all five offset corrections and all five nominal fits. This isolates a failure of pruning under incomplete information. It cannot demonstrate superior model ranking because both openings work.
- In the field, the deterministic tie-breaking and survival scores always led to seating the head first. The hybrid committed the plate north before the event in four trials. Two of those lost the required press. The direct model also made three wrong plate commitments **after** the outage and two before it.
- In freight seed 9 the direct policy sent the crate east to rail after the booking changed to courier. Both search modes excluded the obsolete destination.

These results apply to three guided workcells and two outcomes each. Agent-controlled sensing, arbitrary navigation, sensor noise and structural integrity are outside this test.

## What the policies know

The [policy freeze](https://github.com/Mapped-Assembly/FormaRust/commit/9a95c41787151c4a2b403861d3bed5ce7b50e622) precedes design. Three separate AI authors each received a domain, a distinct uncertainty mechanism and the physical interface. Each worked in a separate context and was instructed to avoid the policy, results and other designs. [Input commitments](https://github.com/Mapped-Assembly/FormaRust/commit/1f554bf4920760e3b407dd7973394f628ac02407) bind each MJCF, opening inventory, capabilities, omission and both possible updates before model trials.

All three modes share the same opaque catalog, single-unit inventory, immediate legality checks, eight-action horizon and maximum of eight model calls. Each verified stroke and release counts as one action. No policy receives the future event, trial number, body names, axis names, file paths or witness paths. All see the same updated public order after an event. The model receives short aliases and chooses one letter. It never supplies low-level controls. Forced actions cost no inference.

| Mode | How it selects a move |
| --- | --- |
| LLM-only | Qwen chooses among immediately executable moves. No goal backchaining, future search or loss estimates. |
| Deterministic | P2.1 inventory search excludes moves without a visible continuation. Maximize the number of survivable single-capability losses, then minimize remaining steps, breaking ties by catalog order. |
| Hybrid | The same filter and estimates, with Qwen choosing among the surviving moves. |

A search failure here means the **visible** graph has no route within budget. A future inspection can change that. Search has a 256-inventory cap per query. Overflow, bad model output, failed physical verification and replay errors invalidate a run. Action exhaustion has a separate terminal status. No agent can request the hidden scenario or roll back a mistake.

## What changes

- [Pump base](field) has one sole plate and two mutually exclusive positions. After one press a foot station loses power. A commitment to the wrong side is irreversible.
- [Freight junction](freight) starts with a rail booking. One lock release triggers a reroute and closes a lane. The crate can still be sent to an open but incorrect destination.
- [Split datum fixture](factory) starts with an ungraded shoe. After one jaw closes, an external inspection reports either a normal or offset datum. An offset shoe requires a physical 8 mm correction. The inspection result is a simulated input. The rework and fitting are measured motions.

The evaluator changes catalog availability, goal or the label of an existing lot. It never moves a body for the agent. FormaRust controls guided presses and MuJoCo supplies the measured contacts and poses. Native replay checks every trial without new inference. Offline audit checks sealed inputs, prompts, model receipts, verified action order, event timing, lot membership and terminal goals.

## Reproduce

Follow the [native setup](../../docs/physical-sandboxes.md) and [model setup](../teams/README.md). Use Qwen2.5-1.5B-Instruct Q4_K_M with the SHA-256 in [freeze.json](freeze.json). Run from the repository root with fresh output paths.

```sh
python scripts/test_uncertainty.py
python scripts/run_uncertainty.py /tmp/check22 --preflight
python scripts/run_uncertainty.py /tmp/bench22 --gguf "$GGUF" --jobs 2
python scripts/run_uncertainty.py /tmp/bench22 --audit --csv /tmp/results.csv
```

Each trial creates a new native session, policy coordinator and inventory. Worker processes retain the loaded weights. Model context resets before each trial and each inference. No response or plan is cached. Timing includes native replay and the initial model load in each worker. The local model uses no paid API. CI runs contracts and native witness paths without downloading weights.

Ten stocked seeds per cell and policy cover five shuffled catalogs crossed with two hidden outcomes. Neighboring even and odd seeds share the opening menu with remapped handles. Seed 1 also runs with a required body omitted. Geometry is fixed within a cell. The 30 stocked trials per policy are matched variations on three designs. The full evidence directory uses cell, seed, omission bit and policy in each folder name.
