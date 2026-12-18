# One policy across three public sandboxes

Run from the repository root with no API key or simulator installation.

```sh
cargo test --locked -p forma-core --test sandbox_generalization -- --nocapture
```

The baseline test emits one JSON record per world and seed. Each record identifies the fixture, seed, number of actions, ordered opaque action handles and verified result. Repeat with the same checkout and seed to reproduce the trace.

| Public order | Goal | Complication |
| --- | --- | --- |
| shelter.json | One covered shelter | Losing the hoist after securing the base forces a longer winch route. |
| freight.json | One dispatch and one remaining checked parcel | Rejecting any parcel makes the exact goal impossible. |
| brackets.json | Two finished brackets | Fabricate a jig and reserve it across batches. |

## Contract

The harness remaps every resource, machine and operation identifier and reverses catalog order on odd seeds. The same stateless FormaRust production planner sees current inventory, exact goal, machines and unordered transformation rules. No scenario selector or scripted route enters the policy. A fresh order starts each trial. All baseline runs allow eight actions and 256 search states per decision.

The test host accepts only the first action, checks machine availability, reservations and stock deltas independently, compares the predicted inventory, and asks again. The evaluator checks exact goal counts. The outage is private until the machine disappears from the observation. Extra tests distinguish impossible goals, action exhaustion and search exhaustion, and reject invalid actions.

## Interpretation

This is a symbolic planning control for #135 and #136. The eight seeds change identifiers and ordering, not the underlying task graphs. The policy has full knowledge of public transformation rules. Hashing is a reproducible relabeling technique, not a secrecy boundary. The test and planner share a process. No model, saved skills, physical execution or independent blind evaluation is involved.

For blind trials, freeze the policy and tool protocol before independent authors reveal new worlds. Keep the evaluator outside the agent process. Replace symbolic transitions with authoritative runtime receipts and measure model cost, intervention and recovery separately for cold starts and skill transfer. Never score these public orders as held-out worlds.
