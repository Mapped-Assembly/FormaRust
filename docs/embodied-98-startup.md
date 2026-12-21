# Issue #98: stationary startup and automatic observations

## Scope

Base: `dev` (`22a63d0`). Branch: `fix/98-so101-startup`.
No `FormaRust-98.patch` was found in Downloads, the project tree or the harness
temporary directory, so the requested changes were implemented directly.
PR #97's question fix is already in this base.

- Exact host opt-in `FORMA_AGENT_SETTLED_START=1` selects the existing
  `--settled-session` runner path; default startup remains unchanged.
- Before inference, an invalid/missing observed revision triggers the ordinary
  scoped `Observe` tool. Initial and post-action measurements reach the model
  without a separate observation-selection inference.
- No read is inserted between queued actions in a single reply. Stale second
  actions still fail authorization. Automatic reads use the normal tool budget.
- Host full snapshots are valid compaction boundaries. The working copy
  coalesces adjacent user blocks; raw journal and replay remain complete.
- No manipulation targets, fixture coordinates, controller, scoring rules,
  model substitution or limit increases were introduced.

## Offline verification

Linux/WSL Ubuntu, Rust 1.95.0, MuJoCo 4.1.0:

- `cargo test --locked --workspace --features forma-service/mujoco`: passed.
- `cargo test --locked --manifest-path spikes/goose/Cargo.toml`: passed;
  live runner 19 passed, 10 environment-dependent ignored in the default run.
- Native `offline_provider_contract` family: 3 passed, covering request budget,
  pause/question/revision/resume and handoff. The measured sequence remains
  `observe → wait → observe`, with **2 requests instead of 4**.
- Native `rejected_commands_preserve_state`: passed, including automatic
  observation after a rejected intent consumed the revision.
- Native `replan_from_observations`: passed; independent replay matched all
  16 commands with zero provider calls.
- `PYTHONPATH=python python tests/test_agent_session.py`: passed with opt-in
  unset and set to `1`, including cancellation, restart and read-only history.
- `scripts/check-so101-startup.py BINARY FIXTURE`: passed on unmodified 5108.
  At time 0, a same-position preview reports all three block/table contacts as
  changes. After the bounded native settle (1.000 simulated seconds), the same
  measured-position preview reports no contact changes. Telemetry is complete;
  no preview executes a live movement.
- `scripts/summarize-embodied-cost.py`: checked against the prior A trace;
  independent evaluation matches the saved result. Revised B2 correctly
  withholds evaluation against the original goal.

The offline provider is test-only. It is not configured in the installed retry.
The original failed paid runs remain preserved in the P13 live report.

## Manual paid retry

Use a freshly installed bundle, seed 5108 and the unchanged original placement
objective. Host configuration:

```text
FORMA_AGENT_SETTLED_START=1
FORMA_OPENAI_MODELS=gpt-5.5
FORMA_REASONING_MODEL=gpt-5.5
FORMA_INFERENCE_ALLOCATION_USD=0.20
```

The allocation is checked between requests; the final response may cross it.
Limits remain 80 requests, 100 tools, 40 mutations, 240 seconds and 1,000,000
reported tokens. Raw traces stay private. No paid retry has been initiated by
the agent, and physical success/cost improvement is not yet established.

Use the summary command documented in `embodied-p13-workspace.md` after the
manual attempt. It reports usage, tool categories, mutation attempts, completed
receipts, simulation time, maximum lift, retention and independent evaluation.
Keep #98 open for review of actual live results.

## Installed readiness

- Built via `scripts/package_demo.py --embodied-agent` at runtime commit
  `367a669`; subsequent commits change documentation/summary reporting only.
- OpenIndustries dev: `cbbce2bd8eda71f21aea7392487f0ff89500be24`.
- OpenForma dev: `237a3b4f265a4673629c54da375970d70bc8cd9f`, wheel 0.4.7.
- Archive SHA-256:
  `d57eff8d348563d0ae6f7b2969443f27d66e880bc595b9c0f696a9240823ffa8`.
- Fresh WSL installation: `/home/isayah/forma-98/project`; separate cache and
  client installation. Launched with installed `forma start`.
- Verified the actual service environment has the four settings above, and
  a host credential is present without exposing it.
- Package, observation scope, independent goal and objective match the prior
  5108 bundle. Existing projects and private traces remain preserved.
- Chromium readiness check: original objective, OpenAI gpt-5.5, enabled
  Start session, no browser errors and no session-start POST.
- [Ready for manual start](../evidence/embodied-p13/live/98-ready.png).
  This is readiness evidence, not a paid run or physical outcome.
- Private run evidence will be under `/home/isayah/forma-98/private/agent-*`.
