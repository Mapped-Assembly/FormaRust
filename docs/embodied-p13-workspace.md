# P13.1 — SO-101 agent workspace

This development workflow connects the OpenIndustries Rust workspace to a local
FormaRust service and Goose. The service selects a single trusted SO-101 trial.
The user can change the objective in the browser without editing the package or
starting a benchmark. All motion is simulated.

## Start on Linux or WSL

Use the [native MuJoCo setup](../.github/workflows/goose-spike.yml) with the
pinned SDK and Rust toolchain, Python 3.12 and Node 22. Use the P13.1 versions of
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
