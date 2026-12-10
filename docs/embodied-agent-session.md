# P4 — objective-driven embodied sessions

P4 extends the existing optional Goose spike. The production runtime remains
the only physics owner. Legacy P2/P3 modes are unchanged. The new session mode
takes a trusted package, observation scope and arbitrary objective text; it
does not consume the evaluator's goal file or contain an action sequence.

## Local authenticated validation (WSL)

Prepare the verified SO-101 fixture as in docs/embodied-manipulation.md. Build
the native service and the Goose spike; use Rust 1.95 and the pinned MuJoCo ABI.

```sh
mkdir -p evidence/p4
printf '%s\n' 'Pick up the orange cube and place it on the green target area.' > evidence/p4/objective.txt
cargo build --locked -p forma-service --features mujoco
cargo build --locked --manifest-path spikes/goose/Cargo.toml --bin live_reasoning
# Configure OPENAI_API_KEY and FORMA_REASONING_MODEL through authorized local env.
# Never put secrets in the transcript, CLI arguments or repository.
timeout --kill-after=5s 300s spikes/goose/target/debug/live_reasoning --session \
  target/debug/forma-service /tmp/so101-forma/machine-package.json \
  /tmp/so101-forma/observation.json evidence/p4/objective.txt > evidence/p4/session.json
```

Keep the exit status and stderr even on failed attempts. Set
`FORMA_SESSION_JOURNAL` to a host-owned JSONL path to durably retain provider
messages/usage and native requests/responses as they arrive, including interrupted
commands. Never reuse an existing trial directory.

The session enforces 100 tools, 40 mutation attempts, 256 effects, 80 inference
requests and a 240 s deadline. Exhausted budgets are terminal. Provider-reported
usage stops new inference after 1,000,000 total tokens; the request crossing that
threshold has already been billed, so this is not a hard total-token or cost cap.
OpenAI requests explicitly limit output to 4096 tokens each. Usage is retained
even when the effect budget is exhausted.

Ctrl-C cancels inference and writes partial session evidence. Native reads have a
15 s timeout and transport ambiguity becomes terminal without retry. Native tool
calls are synchronous, so cancellation may be delayed by that bound; keep the
external process-group watchdog. Rejected native actions remain recoverable,
require a new observation, and are retained in the trace. No hard API-dollar cap
is claimed; provider usage may be unavailable for a cancelled in-flight request.

The example independent goal contract for the existing flat target fixture is
below. Keep it out of the agent's prompt/context; it scores the recorded state,
not the model's final text. For other tasks supply a different declarative
goal and thresholds, not new logic inside the agent.

```json
{
  "kind": "object_placement",
  "object_id": "cube",
  "target_id": "target",
  "up_axis_index": 1,
  "minimum_lift_m": 0.035,
  "minimum_side_force_n": 0.01,
  "horizontal_tolerance_m": 0.025,
  "height_tolerance_m": 0.008,
  "resting_center_offset_m": 0.0145,
  "retention_seconds": 0.5,
  "settle_seconds": 0.5,
  "maximum_sample_gap_s": 0.021,
  "maximum_linear_speed_m_s": 0.01,
  "maximum_angular_speed_rad_s": 0.1,
  "maximum_object_tcp_distance_m": 0.05
}
```

Save this as evidence/p4/goal.json, then run:

```sh
python scripts/evaluate-embodied-session.py evidence/p4/session.json evidence/p4/goal.json evidence/p4/evaluation.json
timeout --kill-after=5s 300s python scripts/replay-embodied-session.py target/debug/forma-service /tmp/so101-forma evidence/p4/session.json evidence/p4/replay.json
```

The evaluator requires canonical monotonic samples, completed agent protocol,
at least one completed action and no observed terminal fault. For object
placement, it checks sampled bilateral contact, lift and near-tool retention,
release, final position and speed, and settling dwell. It is not a proof of
continuous contact between samples or physical support inside a container.
The reference fixture is a flat target, not a container. Replay compares
ordered native commands and scoped responses (including high-frequency samples)
on the same pinned fixture and build, without invoking an LLM.

## Validation gates

- Format/build, run existing workspace/native/WASM and Goose checks.
- Exercise the generic tools and error paths on the real SO-101 and gantry.
- Test budget exhaustion, stale state, rejected action, terminal fault and cancellation.
- Demonstrate at least one authenticated objective-driven physical attempt,
  evaluate independently, and replay it. Preserve all failures and model usage.
- No scripted action selection or hardcoded manipulation coordinates in agent code.
- Keep this PR draft until these gates have evidence.

See `evidence/embodied-agent-session/` for authenticated trials, independent
evaluations, replay results and recorded-state visualization. The goal contract
is supplied only to the evaluator, never to Goose.
