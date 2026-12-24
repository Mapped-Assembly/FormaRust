# Shared material exchange (P1.6)

Build the native service with [MuJoCo](../../docs/physical-sandboxes.md) and set its shared library path. From the repository root, use a fresh output directory.

```sh
python scripts/test_material_exchange.py
python scripts/check_material_exchange.py target/release/forma-service fixtures/teams /tmp/exchange
```

Pass `--case split` to run one variant. Each directory contains the opening world, generated machine package, compressed session with observations, and report with proposals, grants, settled positions, reactions and replay verdict.

Two red handlers try to put two 600 g crates across a travel lane. Two blue handlers try to clear it for three construction robots. All seven robots and both passive free bodies exist at reset. The crates are movable stock, separate from the shelter components.

Both teams run the same deterministic Python policy. The fixture supplies drives, footprints, faces, budgets and target coordinates. Each round, handlers bid on aligned loads by distance gained, then approach cost. A central allocator rotates first choice and reserves each handler, load and swept region exclusively. Compatible pushes share a single native dispatch. FormaRust runs MuJoCo throughout transfer, retraction, travel, assembly and load testing.

A move requires measured bumper force during displacement, settling near the goal and release. Each successful push costs one credit. Re-observation can change the selected load or leave an agent idle. When bidding stops, measured stock and parked handlers constrain subsequent routes. No team or scene identifier selects behavior in the policy.

| Case | Expected observation |
| --- | --- |
| default | Six pushes with teammates working concurrently and a clear route |
| split | One crate starts farther across the lane. Opponents work concurrently and a detour remains |
| short | Blue has two credits. Five pushes leave a detour |
| broken | Suppressing a bumper collision must reject the first transfer |

The checker derives attribution and overlap from force and motion samples and checks native replay even for the negative control. The fixture requires over 0.2 s of simultaneous contact-driven motion for concurrency and over 100 mm of lateral travel for a detour.

The opening exchange is limited to, fixed-facing pushes in parallel lanes before construction. Goals are supplied, with full state observations and centralized reservations. There is no learning, free-form grasping, or ongoing interference in this opening-only mode. The existing deadline match remains separate.

## Continuous competition (P1.7)

```sh
python scripts/check_material_exchange.py target/release/forma-service fixtures/teams /tmp/contest --continuous
```

Use `--case narrow` to isolate a recovery. The runner writes a complete `world` for each case, suitable for another run with `scripts/servo_assembly.py`. The optional `materials.per_trip` setting enables competition during live navigation. The default fixture retains the P1.6 opening exchange.

The same bidders now see the latest settled poses at each eligible travel decision. The allocator checks the entire push and return against every parked and active builder. If only the proposed leg conflicts, the builder holds position while the push executes. After release, the planner replaces the old footprints, discards the proposed leg and searches again. A recovered route gets one protected leg. When search finds no route, another safe push can reopen the lane. Exhausted recovery options stop the run before any blocked travel is dispatched. Invalid geometry and missing physical evidence remain errors.

Disjoint moves use one multi-axis native command. The controller checks measured sweeps, carrier drift during holds, contact, release and credit consumption in the same physics session. Each team has a total move budget and can spend at most two moves on each approach or departure in these cases. The round limit bounds the entire contest.

| Case | What to check |
| --- | --- |
| live | Both teams challenge the approach and return. Later pushes overlap the paired approach |
| narrow | No detour fits. Both crates must be cleared to resume each trip |
| limited | One blue counter-move leaves a detour. A push overlaps the return |
| stall | Same reduced budget in the narrow corridor. No safe route remains |
| fault | A disabled counter-pusher contact invalidates the attempted recovery |

Inspect `exchange` in the report for each proposal, grant, interrupted plan, release time and replacement route. An empty path means the geometric search found no route. Compare with `travel` for the actual resumed leg. The checker counts concurrent motion only when a moving load has positive bumper force while a builder is also moving.

Decisions occur at travel boundaries. In-flight servo commands and tool strokes run to completion. This mode retains centralized reservations, fixed-facing pushes, observed state and deterministic goals. It does not model strategic learning or arbitrary mid-stroke preemption.

## Private team decisions (P1.8)

```sh
python scripts/test_team_policy.py
python scripts/check_material_exchange.py target/release/forma-service fixtures/teams /tmp/private --private
```

Use a fresh directory. Add `--case adaptive`, `--case offset`, `--case sighted` or `--case blind` for one trial. The last two have the same corridor, opening poses, seed and budgets. Only the second team's sensing radius changes from 395 to 300 mm. The shorter range leaves both displaced loads unseen and the route blocked.

Set `materials.sensor_mm` to a map of every team ID to its positive finite radius in millimeters. This requires the continuous exchange mode. Omitting the map preserves the full-state P1.7 policy.

At each eligible decision, each team shares current XY readings within range of any of its handlers. The host assigns local aliases on first sight. It remembers that team's verified release positions and flags a reversal only when the load is visible again and has moved horizontally by at least the minimum push distance. Unseen loads cannot be targeted from memory.

Each team runs the same Python decision function in a fresh process. Its JSON input contains visible loads, local opportunities, reversal flags and its own credits and trip allowance. Opponent goals, budgets, machine names, motion plans and global state are excluded. Both teams decide against the same observation before any move is executed.

- **Advance** selects compatible actor and load pairs up to the available allowance. Fresh opportunities rank first, then progress toward the team's target minus 15% of approach distance.
- **Probe** limits the team to its first choice if the allocation would include a reversed placement. This preserves credits for another observation.
- **Hold** spends nothing when the team lacks an opportunity or permission to move.

The referee checks offer indices, tests hidden obstacles, arbitrates shared reservations and controls the drives. It can reject a proposal without replacing it. Only physically verified releases update private placement memory. The service still owns MuJoCo stepping, feedback, production planning and replay.

Inspect `team_history` in the session or report for decisions including holds and vetoed proposals. Compare each timestamp with `exchange` for the actual grants. The checker reconstructs observations from native frames, reruns the policy, and checks that every grant was requested. These evaluator logs contain both teams' private data.

This is deterministic strategy selection for material handlers. Sensing is radial with shared team observations, perfect in-range measurements and no visual occlusion. The process boundary separates policy inputs for trusted code. It provides no operating-system sandbox. Builder navigation and safety arbitration retain global observations.

## Language model strategies (P1.9)

Use Python 3.11+, the native service above and a fresh output directory. For local inference, download [Qwen2.5-1.5B-Instruct Q4_K_M](https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF/resolve/main/qwen2.5-1.5b-instruct-q4_k_m.gguf) into the working directory. The tested SHA-256 is `6a1a2eb6d15622bf3c96857206351ba97e1af16c30d7a74ee38970e434e9407e`.

```sh
python -m pip install llama-cpp-python==0.3.16
python scripts/run_team_llm.py run target/release/forma-service fixtures/teams /tmp/llm-open \
  --case adaptive --gguf qwen2.5-1.5b-instruct-q4_k_m.gguf
python scripts/run_team_llm.py audit /tmp/llm-open
```

For hosted inference, set FIREWORKS_API_KEY in the environment and replace the GGUF option with `--fireworks-model "$MODEL_ID"`. This sends each team's scoped prompt to Fireworks and may incur charges. Use `--max-calls` to set the limit per team (default 8, range 1–32). Invalid replies, provider errors and exhausted budgets stop the trial. Forced holds cost no calls. Regular fixture checks remain offline.

Both teams use the same weights in separate requests from the same physical snapshot. Each sees local aliases, move gains and gaps, observed reversals, its remaining allowances and its own last strategy and verified completion count. The model picks a compatible batch, a single move or a voluntary hold. The menu supports up to 26 options. Local decoding uses ChatML and greedy single-token letter scores. The referee checks reservations and hidden collisions before FormaRust and MuJoCo execute and verify motion. The fixture selects the world and seed. Neither team receives case names or expected outcomes.

Inspect `team_history` for prompt hashes, options, labels, usage and local scores. The live run replays native commands without inference. The separate audit checks saved replay status, reconstructs private decisions and compares grants with dispatches. It requires neither weights nor credentials. Logs contain both private views.

In seed 1 trials, Qwen2.5-1.5B switched between batch and single moves on both teams in the adaptive case. Qwen2.5-0.5B chose batches throughout its actionable turns in adaptive and sighted. These runs demonstrate bounded strategic choices. They do not measure win rate or train the models.

## Multi-step planning and persistent memory (P1.10)

Pass `--memory` with either model provider to enable planning. Use a fresh directory for each match and the same memory file for successive matches. Omit the flag for the single-turn P1.9 baseline.

```sh
runs=$(mktemp -d)
for match in cold warm; do
  python scripts/run_team_llm.py run target/release/forma-service fixtures/teams "$runs/$match" \
    --case adaptive --gguf qwen2.5-1.5b-instruct-q4_k_m.gguf --memory "$runs/teams.json" || exit 1
done
python scripts/run_team_llm.py audit "$runs/warm"
```

Each team asks for three tactics in order, in one independent completion. The model can repeat or combine any of the following.

| Letter | Intent at the next actionable turn |
| --- | --- |
| A | Request the compatible batch within the current allowance, or one move if only one fits |
| B | Request the highest-gain move |
| C | Request the shortest approach |
| D | Voluntarily hold |

Each step binds to the team's current visible offers. With no legal moves the queue pauses. A newly observed reversal or an incomplete grant invalidates the remaining steps. The next actionable turn requests a replacement. The referee retains collision checks and exclusive reservations. Only verified releases count as completed moves.

The trusted host stores up to eight recent outcomes per team, including tactic, requested and completed counts and how many offers were reversed at decision time. Only that team's rows enter its next prompt. New matches reset aliases, pending plans, physical state and budgets. Team IDs must remain stable. Use a separate file for each roster or experiment and one writer per file. The CLI atomically replaces it after successful construction, native replay and offline audit. A failed match keeps its evidence in the output directory and leaves the previous file intact.

Inspect `team_history` for plan numbers, steps and pending letters. Only fresh calls include `inference` and a trigger. Compare `final_memory` with the next run's `initial_memory`. The audit reconstructs decisions from the saved opening history and native frames without reading today's memory file or calling a model. The host can see both histories. These records provide context for frozen weights and must be excluded from independent cold-start trials.

## Objective decomposition and capability discovery (P1.11)

Use the model setup from P1.9. Run from the repository root with a fresh output path.

```sh
runs=$(mktemp -d)
python scripts/run_team_llm.py run target/release/forma-service fixtures/teams "$runs/match" \
  --case adaptive --gguf qwen2.5-1.5b-instruct-q4_k_m.gguf \
  --objectives --memory "$runs/teams.json"
python scripts/run_team_llm.py audit "$runs/match"
```

With `--objectives`, each team tries to place and keep as many visible items as possible at its own declared `goal_x_mm`. Omit `--memory` to start cold and keep outcomes only in the match evidence. Without `--objectives`, the earlier modes remain available.

1. At the first actionable turn, the model sees its own objective, credits, visible item count and robot aliases. It requests a live capability feed for one robot or the full team. It can query again if the roster changes or only unselected robots have offers.
2. The host projects current feasible actor and item pairs from private observations. The model sees the selected feed, positions, gains, approach gaps, reversals and bounded private history. It assigns each pair to wave A, B or C or omits it with D. For example, BA requests the second pair first, then the first pair. AA requests both together. There is no scene-authored sequence.
3. The referee checks the current allowance, hidden obstacles and reservations. Each requested pair must still be visible and eligible. A lost assignment, new capability, newly observed reversal or incomplete grant invalidates queued work. Verified releases gate the next wave. FormaRust and MuJoCo retain motion, contacts and construction execution.

Discovery and assignment share the per-team call limit. The protocol supports up to 25 robot aliases and eight offers per scheduling request. Malformed answers, duplicate item assignments and conflicting simultaneous actor assignments fail closed. The host can split a wave to honor the current allowance.

Inspect `team_history` for `discovery`, `subscribed`, `objective`, ordered `waves` and selected offer indices. Compare assignments with `exchange.grants` to distinguish proposals from physical work. E denotes an assignment in outcome memory. The audit replays both model decisions from receipts without live inference.

This mode covers material placement through the shared handler interface. The construction robots still use the production planner. An agent can only schedule capabilities exposed by its world. It cannot invent drives, create resources, or certify its own success.

## Opposing production objectives (P1.12)

Use the model setup from P1.9 and a fresh output directory.

```sh
runs=$(mktemp -d)
python scripts/run_team_llm.py run target/release/forma-service fixtures/teams "$runs/match" \
  --case adaptive --gguf qwen2.5-1.5b-instruct-q4_k_m.gguf \
  --production --memory "$runs/teams.json"
python scripts/run_team_llm.py audit "$runs/match"
```

The `producer` field in `private.json` names the team responsible for the world's declared goal. In this fixture Blue controls the construction capabilities and clears the lane. Red tries to prevent completion by placing movable stock in the lane. The fixture declares target positions, machine bindings and physical prerequisites. Neither a build sequence nor team names appear in the policy.

The producer receives an anonymous catalog of machines, consumed inputs, reusable tools and outputs, plus verified inventory and the requested final inventory. At each production decision the host works backward from missing outputs and filters out unavailable operations. The LLM selects a ready operation or a pair of independent operations for joint approach. The second operation must still be ready after the first verified release. Both teams continue to discover and schedule material moves during travel. Red sees only its own mission and private handler observations.

The model never supplies drive positions. Travel planning, reservations, MuJoCo contact checks, release, dwell and body identity remain authoritative. Inspect `production` in the report alongside `team_history` and `exchange`. A production receipt includes its boundary in the material history. The audit reconstructs interleaved calls, checks the chosen operations against native strokes and follows consumed bodies into the final lots.

Production mode implies `--objectives` and defaults to 16 calls per team across discovery, handling and production. Other modes retain eight. Use `--max-calls` to override either. A missing tool, exhausted budget or blocked route stops the run. A failed trial does not publish memory. Try `--case blind` with a fresh directory for the restricted-sensing negative control.

This is a bounded single-unit production interface. The catalog supports at most 24 operations and 26 current choices. The planner cannot invent new machine skills, change a robot's physical mounting or guarantee a solution after a poor choice. Only eligible tasks can be reordered. The default runner without `--production` retains the original production planner.
