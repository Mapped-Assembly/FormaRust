# P2.7 — When does inspection pay?

The same frozen policy chooses whether to inspect a remembered control before each job. It sees numeric costs, measured durations, past motion and the current goal. It has no access to profile names, future jobs, disturbance times, machine identities or hidden control bindings.

| Total cost over 21 streams | Risk policy | P2.6 adaptive | Always inspect | Trust cache |
| --- | ---: | ---: | ---: | ---: |
| Rush | 857.26 | 911.50 | 1,276.63 | 921.38 |
| Scarce | 931.51 | 1,175.50 | 1,276.63 | 2,241.38 |
| Precision | 373.60 | 913.42 | 373.60 | 2,986.06 |

The risk policy had the lowest measured cost under rush and scarce pricing and tied routine inspection under precision pricing. The [results](results.csv) include each charge category, simulated seconds and outcomes. These totals depend on the chosen prices and disturbance frequencies.

| Risk policy | Extra probes | Failed jobs out of 105 | Scrapped parts | Perfect streams out of 21 |
| --- | ---: | ---: | ---: | ---: |
| Rush | 18 | 16 | 7 | 6 |
| Scarce | 45 | 9 | 0 | 12 |
| Precision | 130 | 0 | 0 | 21 |

Rush pricing reduced cost by 6.0% relative to P2.6 adaptive but increased scrap from three parts to seven. Scarce pricing reduced cost by 20.8% and eliminated scrap. Nine reversible jobs still missed their targets.

On the twice-remapped travel gauge, identical evidence produced a 39.5% estimated risk before the final stroke. Under rush pricing the agent estimated 2.77 units of loss versus 7.37 to check. It skipped inspection and pressed the wrong control. With only the scrap price raised, the expected loss rose to 37.53. The agent inspected, detected the mismatch and found the correct control.

## Price assumptions

These are synthetic cost units. Each profile covers the same 21 streams of five jobs across the three [P2.6 machines](../change). Rush and scarce differ only in the cost of a wasted part. The [policy and prices](https://github.com/Mapped-Assembly/FormaRust/commit/c2bdef6b06cacefe8548e882b919c173339deab2) were frozen before collection.

| Profile | Per inspection | Per simulated second | Per failed job | Per wasted part |
| --- | ---: | ---: | ---: | ---: |
| Rush | 1 | 3 | 5 | 2 |
| Scarce | 1 | 3 | 5 | 90 |
| Precision | 1 | 0.5 | 35 | 90 |

The ledger bills every calibration stroke and extra probe, all elapsed MuJoCo time from the initial observation through final withdrawal, and each missed or unresolved job. A wrong full press also costs one unit of material. Retained marker movement and physical contact establish that the wrong stroke occurred. Scrap is an accounting assumption. The simulation has no material inventory or recycling process. Model and host compute time are excluded.

## Decision rule

1. A missing mapping requires exploration. For known controls, the policy estimates the frequency of contradictory feedback as `(1 + jobs with a mismatch) / (5 + completed jobs)`. This starts at 20%. Multiple surprises in the same job count once.
2. With `age` job boundaries since the last measurement, the estimated risk is `1 - (1 - frequency)^age`. Expected loss is risk times the failed-job price, plus risk times the scrap price for a full press.
3. A check costs its inspection fee plus the delay rate times the running mean duration of short strokes. If a check disagrees, the policy estimates a uniform search through the remaining controls. For N controls the resulting estimate is `check cost × (1 + risk × N / 2)`.
4. Inspect when expected loss exceeds expected inspection cost. Ties favor reuse. The control map stays fixed during each job. After an unexpected displacement, old associations are discarded and the measured response is retained.

The mismatch estimate is a heuristic. Some changes are invisible and multiple rotations can cancel. The policy compares the next decision only. It does not optimize future information gain, lost production capacity or long-term cost.

## Evidence and reproduction

Each of the 63 new native sessions physically repeats calibration using the matching archived Qwen replies. No new model calls are required. Qwen only set the original calibration order. Deterministic code makes the pricing decisions. FormaRust and MuJoCo execute all strokes and replay the commands. The three price-independent P2.6 comparisons use 63 archived native sessions, each charged at all three price schedules. The resulting 252 accounting rows cover 126 distinct sessions.

Use the [native setup](../../docs/physical-sandboxes.md) and a P2.6 GGUF archive. If generating that archive, follow the [P2.6 instructions](../change/README.md). Start a new output directory for collection.

```sh
FORMA_TRANSFER_BINARY=target/release/forma-service python scripts/test_risk.py
python scripts/run_risk.py /tmp/bench27 --source /tmp/bench26 --jobs 3
python scripts/run_risk.py /tmp/bench27 --source /tmp/bench26 --audit
```

Offline audit reconstructs all decisions from the physical receipts, checks matched calibration and pre-change histories, then verifies ledger.csv and results.csv. The session histories record risk, expected loss and expected inspection cost for each priced decision. CI uses a fixed calibration order to test two scrap prices against the same hidden last-job change.
