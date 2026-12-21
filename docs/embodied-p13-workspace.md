# P13.3 — SO-101 agent workspace

This development workflow connects the OpenIndustries Rust workspace to a local
FormaRust service and Goose. The service selects a single trusted SO-101 trial.
The user can change the objective in the browser without editing the package or
starting a benchmark. All motion is simulated.

## Use an installed workspace

Use a workspace distribution built with `--embodied-agent`. Older component
pins continue to select their original bundle. The host launches the local
runner only after **Start session**. No model is called just by opening a
project, reviewing history, or selecting a model.

Before running `forma start --workspace ./project`, set the credential
privately on the host and list the permitted model IDs in the matching
environment variable. Restart the host after changing these settings.

| Provider | Host credential | Comma-separated model IDs |
| --- | --- | --- |
| OpenAI | OPENAI_API_KEY | FORMA_OPENAI_MODELS (defaults to FORMA_REASONING_MODEL) |
| OpenRouter | OPENROUTER_API_KEY | FORMA_OPENROUTER_MODELS |

Choose a model that supports tool calls. If FORMA_INFERENCE_ALLOCATION_USD is
set, only OpenAI gpt-5.5 can be selected because its prices are pinned. The
browser receives the configured choices and never needs credentials. The
chosen provider receives the objective, questions and simulated measurements.
Missing configuration leaves the scene editor and recorded history available.

For the stationary SO-101 example, opt into native initialization with
`FORMA_AGENT_SETTLED_START=1` in the host environment before `forma start`.
Only this exact value selects `--settled-session`; the browser cannot opt in.
The existing bounded native settle runs before inference and remains in replay
evidence. Use it only for stationary scenes, not moving-start tasks.

The host supplies the ordinary scoped observation before the first inference
and after actions/waits or rejected actions that consume its revision. These
reads count against the same tool budget and retain full native replay evidence.
They do not authorize a second action queued in the same model reply. Explicit
`observe` remains available; snapshots and deltas retain their normal base chain.

For the issue #98 comparable retry, set `FORMA_INFERENCE_ALLOCATION_USD=0.20`
and select OpenAI `gpt-5.5`. This is a request-boundary allocation, not a prepaid
hard cap: a completed in-flight response can cross it. Other limits are unchanged.
Opening the workspace does not start paid inference.

After a completed session, export measurements without the provider transcript:

```sh
python3 scripts/summarize-embodied-cost.py /private/agent-ID/session.json /bundle/agent/goal.json
```

The summary includes request/token/cost counters, categorized tools, mutation
attempts, completed receipts, simulation time and independent lift/retention/final
evaluation. Interrupted sessions may have only `events.jsonl`; preserve that
partial evidence and do not treat missing final usage or evaluation as zero.

Append `?agent=so101` to the workspace URL, or `&agent=so101` if the URL
already has a query string. This reveals the launcher without starting a session.
Select **SO-101 agent**. **Session history** reads
saved attempts from the project's `.forma/agent-history` directory. Use the
event slider to inspect earlier measured poses. The viewer does not execute
archived commands. A refresh reconnects to the current live attempt using
its session ID and ordered event cursor. When the service exits during an
attempt, the last checkpoint is marked interrupted or cancelled. A new
process never silently resumes a previous robot task.

The archive contains objectives, user questions and replies, tool summaries,
measurements, scene revisions, usage and outcomes. Keep the project private.
Raw provider transcripts are excluded from these records. The separate
developer trace option below can retain raw transcripts.

## Start from source on Linux or WSL

Use the [native MuJoCo setup](../.github/workflows/goose-spike.yml) with the
pinned SDK and Rust toolchain, Python 3.12 and Node 22. Use the P13.3 versions of
both repositories. In the FormaRust checkout, configure OPENAI_API_KEY and
FORMA_REASONING_MODEL in the host environment. Keep them out of the browser
and source tree. Starting a session can incur inference charges.

```sh
cargo build --locked -p forma-service --features mujoco
cargo build --locked --manifest-path spikes/goose/Cargo.toml --bin live_reasoning
trial_root="$(mktemp -d)"
python3 scripts/prepare-embodied-p56.py "$trial_root/prepared"
export FORMA_AGENT_HISTORY="$trial_root/history"
export FORMA_AGENT_TRIAL="$trial_root/prepared/A/5108"
export FORMA_AGENT_RUNNER="$PWD/spikes/goose/target/debug/live_reasoning"
export FORMA_AGENT_EVALUATOR="$PWD/scripts/evaluate-embodied-session.py"
mkdir -m 700 "$trial_root/traces"
export FORMA_AGENT_TRACES="$trial_root/traces"
target/debug/forma-service serve --port 18313 --allow-origin http://127.0.0.1:5173
```

In a second terminal, from OpenIndustries, run `npm ci` and
`npx vite --host 127.0.0.1`. Open
[the service workspace](http://127.0.0.1:5173/?runtime=rust&agent=so101&endpoint=http://127.0.0.1:18313).
Select **SO-101 agent**. Review the objective and choose **Start session**.
The viewport displays measured body envelopes for the observed gripper jaws,
parts and destination. The scope omits the rest of the robot. The display
updates at native responses and uses the last sample of each motion.

## Ask, pause and redirect

**Ask** reads the current simulated feedback and sends the question to the
selected provider with no tools. It works while running or paused. The answer
is model-generated and cannot submit a motion or modify the objective. The
question context retains the last three exchanges. The archive keeps the full displayed exchange.

1. Choose **Pause** and wait for **Paused**. A pending command can take the
   duration of the current inference or native step. Stop remains available.
2. Ask “What are you holding?” Compare the answer to the measured contacts
   and grasp state. Simulation time must stay fixed while paused.
3. Enter the entire replacement goal, choose **Update objective** and wait
   for confirmation. The session remains paused.
4. Choose **Resume**. The same native process continues. Pending tool calls and
   stale trajectory authorizations are discarded. The motion agent needs a new
   observation before it can act. A changed goal disables the original scorer.
   A clean revised run ends as unverified.

Pausing keeps the scene write lock and the wall clock continues. Every control
uses a scoped read. Questions also share the inference and reported-token
limits. A question can consume the remaining budget or end the session on a
provider error. Full evidence directories can include user questions, answers,
objectives and provider usage. Treat them as private.

## What to verify

- Check that the tool log and simulated time advance before termination.
  Stop a running attempt. Wait for cancellation before starting again.
- Start a new attempt with the supplied objective. It starts from the original
  fixture. Compare the result with evaluation.json in the session directory.
  Only a clean runner exit and a passing independent goal check can show passed.
  Changed text has no matching ground truth and finishes unverified on a clean exit.
- Keep the host files immutable during execution. The optional FORMA_AGENT_TRACES
  directory retains sensitive local evidence including provider transcripts.
  Each directory has a session-id.txt. Without this setting only the current
  temporary trace is held until replacement or normal shutdown. Cancellation can
  leave just a partial journal. Raw traces stay outside the history browser.

## Service contract

Use the existing workspace and session identity headers and exact permitted
origin. POST /v1/agent/machine with {} opens or checks the trusted scene and
returns its ID, revision, suggested objective and most recent agent session ID.
POST /v1/agent/sessions accepts scene_id, revision, objective and an optional provider/model pair. The
service rejects stale snapshots and concurrent writers. GET
/v1/agent/sessions/{id}?after=0 returns ordered events, the next cursor,
status and any independent evaluation. POST /v1/agent/sessions/{id}/cancel
requests termination. Poll until terminal. The latest session is available
until another starts or the service exits.

The runner enforces its existing generic session limits including 100 tools,
40 mutation attempts, 80 inference requests and 240 seconds. The host adds
a 300-second process watchdog. These limits do not guarantee a dollar cap.
The UI receives native tool names and feedback, never provider transcripts.
The native runtime owned by the Goose session is the sole simulation writer.
Display poses do not commit changes to the saved editor scene.

Run the offline HTTP regression with
`PYTHONPATH=python python3 tests/test_agent_session.py`. It replays archived
evidence through a test runner. A live provider attempt is a separate check.


### Control protocol

POST a JSON object to `/v1/agent/sessions/{id}/control` using the current
session ID. For example, the first command can be
`{"sequence":1,"action":"pause"}`. The four actions are pause, ask, revise
and resume. Ask and revise require a nonempty text field up to 4096 UTF-8
bytes. Use the last reported sequence plus one. Only one command can be pending.
Poll the session for its acknowledgement before submitting another. After a
lost response, read the current sequence and events before deciding what to do.
Cancellation remains a separate endpoint and can interrupt pending commands.
The workspace service and runner must be built from the same revision.

The offline_provider_contract_controls test in the Goose workflow replaces
a proposed wait before dispatch, checks an isolated question, then verifies
the new objective, fresh observation and cumulative usage against native feedback.


### Provider and archive endpoints

The machine response includes `choices`. Pass an exact `provider` and `model`
pair with a start request. Omitting both preserves the original OpenAI
default. GET `/v1/agent/history` lists summaries. GET
`/v1/agent/history/{id}` returns the archived event projection. The history
API has no control or replay endpoint.

## Checking immediate closure offline

The packaged seed 5108 workspace uses the P5.6 cohort B contact-aware
controller with its 2 N hold setting. Cohort A remains available for comparison.
The runner requests a checked gripper action. An immediate close is simulated
on a copy of the current state before dispatch. A predicted fault or incomplete
forecast leaves the live state unchanged. A full grasp forecast can simulate
opening and approaching first, so its result cannot authorize an immediate close.

With a MuJoCo-enabled service in FORMA_TEST_BINARY, run the following from
the repository root. The last command requires Python Playwright, Chromium
and a built OpenIndustries checkout with the fault display.

```bash
work=$(mktemp -d)
python3 scripts/prepare-embodied-p56.py "$work/trial" --workspace-example
python3 scripts/check-so101-startup.py "$FORMA_TEST_BINARY" "$work/trial/fixture"
python3 scripts/check-so101-closure.py "$FORMA_TEST_BINARY" "$work/trial/fixture" --fault-events "$work/events.json"
python3 scripts/check-so101-fault-browser.py "$FORMA_TEST_BINARY" "$work/trial" ../OpenIndustries/dist "$work/events.json" "$work/browser"
```

The closure test uses the two archived P5.2 approaches. The legacy failure
is declined before motion. An intentional low-level replay then checks the
same diagnostic against the live 3 mm guard. The legacy reference and both
contact-aware closes complete. The browser test feeds the recorded native
events through an offline runner and checks the fault before and after restart.
These checks cover closure only. Lift, retention and placement need separate
measurements from an independently scored run.

For the private #100 session, run the following on the original host.

```bash
python3 scripts/audit-so101-closure.py "$TRACE_DIR/agent-Q9UnQy/session.json" "$work/trial/goal.json" --revision 1131
```

This prints comparisons against the measured pre-close state and the original
goal. Unknown fields appear as null. A recorded response preceding the close
request establishes ordering in the saved conversation only. It cannot
establish how the model interpreted that response. Keep the raw session private.
