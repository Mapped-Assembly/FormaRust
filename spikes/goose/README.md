# Goose P0 compatibility spike

Tracks #52. This isolated Cargo workspace tests exact oi-kit alpha.15 pins alongside forma-core without changing the production workspace, service or WASM dependency graph. It is a dependency/API compile probe, not a functioning agent or physics benchmark.

## Run
Rust 1.95.0 or later:
```sh
cargo test --locked --manifest-path spikes/goose/Cargo.toml
```

CI covers Windows and Linux without credentials. Direct pins match the documented example; the isolated Cargo.lock pins the resolved transitive dependencies.

## Verified by upstream documentation, not execution
- Native StateMachine, ToolOperation, InferenceRunner, SessionLoader and EffectHandler.
- Typed tools, cancellation, session effects, max-turn operation, provider choice, usage events.
- Apache-2.0 upstream project license; transitive licensing still needs review.
- Official example uses a tool-capable OpenAI model configured by environment; no credentials in source.

## Next validation gate
Implement a minimal restricted typed observation tool and a deterministic mock-provider session with a tool result followed by another inference step. Verify cancellation, bounded turns, persisted conversation and usage. Run an explicit opt-in live provider trial with a time/token budget. No shell/filesystem/network tools exposed to the model beyond the selected provider transport. Do not treat this compile probe as proof of successful tool execution.

If native integration is blocked, evaluate Goose as a subprocess via ACP with scoped MCP tools. Keep world authority in FormaRust either way.

References:
- https://goose-docs.ai/docs/oi-kit/hello-world/
- https://docs.rs/crate/oi-kit-agent/0.1.0-alpha.15
- https://github.com/aaif-goose/goose

## Live reasoning probe (P2)
Generate real observation evidence using the native/WASM E2E script with `FORMA_EXECUTION_EVIDENCE` set to an existing directory, then configure `OPENAI_API_KEY` and `FORMA_REASONING_MODEL` locally:
```bash
cargo run --locked --manifest-path spikes/goose/Cargo.toml --bin live_reasoning -- evidence/embodied-observation.json
```
The opt-in Live Goose embodied reasoning workflow runs this sequence and uploads evidence. A live credential and model are required; no mock fallback. The model must call observe, propose an absolute slide target for a new TCP goal, and finish. The evaluator checks the proposal independently against measured displacement with 0.5 mm tolerance. Only those two tools are registered; the proposed motion is not executed. The probe is bounded by 90 seconds and 32 applied effects, not a hard token/cost ceiling. This tests one-axis reasoning, not general robot task completion. A workflow on a new branch may need to be registered on the default branch before manual dispatch; use the local command in that case.

The JSON report includes the full conversation (tool requests and results),
structured observation, provider usage records with token counts when reported,
latency, and independent evaluation bounds. Failures after provider initialization
also retain this report. A proposal must be finite and within the declared axis
limits as well as meeting the measured-displacement tolerance.

Local verification on WSL2 passed native/WASM physical E2E, including the moving
TCP and real floor/payload contact observations. Goose compilation, tests,
formatting and clippy passed with Rust 1.95.0. The subsequent opt-in live trial
with `gpt-5.5` passed: the model called `observe`, then proposed an absolute slide
target of 63.002 mm from the measured 40.0021186 mm joint and 0.0500021186 m TCP
position for a 0.073002 m TCP goal. The independent 0.5 mm evaluator passed.
Three provider calls used 2,071 input and 277 output tokens in 7.50 seconds.
This is one action-proposal trial; no proposed motion was executed and no general
manipulation success is claimed.

## P3: persistent native execution

Generate `interactive-cell/` with `FORMA_EXECUTION_EVIDENCE` set when running
`scripts/test-execution.mjs`, then run:

```bash
cargo run --locked --manifest-path spikes/goose/Cargo.toml --bin live_reasoning -- \
  --execute target/debug/forma-service \
  evidence/interactive-cell/machine-package.json \
  evidence/interactive-cell/observation.json
```

`OPENAI_API_KEY` and `FORMA_REASONING_MODEL` are required. `FORMA_GOAL_X_M`
optionally selects a feasible scene-X goal in meters (default: initial X + 0.023).
The host supplies only the objective and revision-checked tool transport. Goose
selects the package action and parameters; canonical FormaRust executes it on
one persistent native MuJoCo instance. The two exposed tools are `observe` and
`execute_action`; no shell or filesystem tools are exposed.

The report retains initial capabilities, each model observation, action receipts,
conversation, provider usage and independently queried final measurements. Action
receipts expose scoped observations, not unrestricted engine feedback. Passing
requires measured XYZ agreement within 0.5 mm, actual motion, at least one
completed action, and the agent observing after its action. A target reached by
timed-out actions alone does not pass the strict completion benchmark.

Four action attempts and a 90-second reasoning deadline bound each trial. Calls
to the local physics process are synchronous; an outer process timeout is still
recommended for a broken/unresponsive native host. This is not a hard API cost cap.

For the recovery experiment, copy the generated fixture and shorten
`joint_target.completion.timeout_s` to 0.8 seconds, then use `FORMA_GOAL_X_M=0.13`.
This deliberately allows a long action to time out after partial motion; the
model must use actual feedback to continue. The original 0.5-second experiment
is also retained, including its strict-completion failure. See the complete
results and reproducible independent audit in `evidence/embodied-p3/report.md`
and `scripts/evaluate-embodied-p3.py`.
