# P13.2 — SO-101 agent workspace

This development workflow connects the OpenIndustries Rust workspace to a local
FormaRust service and Goose. The service selects a single trusted SO-101 trial.
The user can change the objective in the browser without editing the package or
starting a benchmark. All motion is simulated.

## Start on Linux or WSL

Use the [native MuJoCo setup](../.github/workflows/goose-spike.yml) with the
pinned SDK and Rust toolchain, Python 3.12 and Node 22. Use the P13.2 versions of
both repositories. In the FormaRust checkout, configure OPENAI_API_KEY and
FORMA_REASONING_MODEL in the host environment. Keep them out of the browser
and source tree. Starting a session can incur inference charges.

```sh
cargo build --locked -p forma-service --features mujoco
cargo build --locked --manifest-path spikes/goose/Cargo.toml --bin live_reasoning
trial_root="$(mktemp -d)"
python3 scripts/prepare-embodied-p56.py "$trial_root/prepared"
export FORMA_AGENT_TRIAL="$trial_root/prepared/A/5108"
export FORMA_AGENT_RUNNER="$PWD/spikes/goose/target/debug/live_reasoning"
export FORMA_AGENT_EVALUATOR="$PWD/scripts/evaluate-embodied-session.py"
mkdir -m 700 "$trial_root/traces"
export FORMA_AGENT_TRACES="$trial_root/traces"
target/debug/forma-service serve --port 18313 --allow-origin http://127.0.0.1:5173
```

In a second terminal, from OpenIndustries, run `npm ci` and
`npx vite --host 127.0.0.1`. Open
[the service workspace](http://127.0.0.1:5173/?runtime=rust&endpoint=http://127.0.0.1:18313).
Select **SO-101 agent**. Review the objective and choose **Start session**.
The viewport displays measured body envelopes for the observed gripper jaws,
parts and destination. The scope omits the rest of the robot. The display
updates at native responses and uses the last sample of each motion.

## Ask, pause and redirect

**Ask** reads the current simulated feedback and sends the question to the
selected provider with no tools. It works while running or paused. The answer
is model-generated and cannot submit a motion or modify the objective. The
question context retains the last three exchanges. Long-term history belongs
to P13.3.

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
  leave just a partial journal. No general history browser is provided.

## Service contract

Use the existing workspace and session identity headers and exact permitted
origin. POST /v1/agent/machine with {} opens or checks the trusted scene and
returns its ID, revision, suggested objective and most recent agent session ID.
POST /v1/agent/sessions accepts only scene_id, revision and objective. The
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
