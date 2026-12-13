# P5.7 stationary scene initialization and planned steps

P5.6 recorded 26 requests at revision zero and one later request. In 24
startup requests the selected route only reported part-to-table contact
at the first physics tick. Two also reported jaw contact. The one clean
plan arrived just before the session ran out of money. These are motion
requests, and several came from the same seed.

## Runtime contract

Use `settle` only for an idle stationary scene at revision zero. The native
operation takes `epoch` and `expected_revision`. The direct browser handle
exposes `settle(epoch, revision)`. Both use the shared Rust scheduler. This
is an explicit live operation. Loading a scene or asking for a forecast
does not advance time.

The operation holds the initial controls for up to one simulated second,
rounded down to a whole timestep. It rejects work over 10,000 steps before
stepping. The ordinary physical guards remain active on every sample.
To report `settled`, the final 100 ms must have complete pair telemetry,
the same set of positive-force geometry pairs and body speeds at or below
0.001 m/s and 0.01 rad/s. A moving scene or missing velocity telemetry
returns `settling_inconclusive`. Observe again to obtain the new revision.

The visible, continuously loaded pairs are reported as support candidates.
No geometry, body name or contact pair gets an exemption. The forecast
still reviews new loads and increased penetration. It also treats renewed
loading after separation as a contact change. Faults and predicted grasp
loss still reject a candidate. Sampled evidence cannot certify continuous
clearance.

## Agent behavior

For stationary benchmark runs, `--settle-before-inference` on
`scripts/run-embodied-p5.py` selects the Goose `--settled-session` mode.
The normal `--session` mode preserves the initial clock for scenes whose
motion matters. Keep the existing credential, allocation and feasibility
checks. The host records the initial observation, settling command and
scoped samples. Inconclusive initialization or a physical fault ends the
session before inference. The agent must observe before choosing a motion.

- `plan_trajectory` always remains read-only.
- `plan_and_execute_step` explicitly requests one physical action. It plans
  and dispatches under the same session lock through the existing
  `execute_planned_step` checks. A review result returns without dispatch.
  Each phase consumes a tool attempt, and dispatch consumes one mutation.
  Only the first leg is sent. Re-observe and reassess before moving again.
- Generic sessions admit at most six geometric and two dynamic grasp
  previews per epoch and revision. The categories have separate allowances.
  Exact repeats are declined. Re-reading a revision grants no new allowance.
  Declined calls count against tool limits and retain their attempted goals.
- The model receives smaller observations and action receipts. It can
  inspect individual objects and request full capabilities. The trace keeps
  complete native results, including recorded motion samples and all plan
  candidates. Reduced JSON bytes do not directly measure token or cost savings.

## Credential-free validation

From a checkout with the pinned native MuJoCo engine, Rust toolchain,
Python and the repository's native library environment variables, run

```sh
cargo build --locked --release -p forma-service --features mujoco
python scripts/validate-embodied-p57.py target/release/forma-service /tmp/p57
```

Choose a new output directory. The script verifies the 24 compressed P5.6
agent recordings, restores the frozen A and B suites and extracts all 27
agent proposals. Each startup proposal runs in a fresh simulation after
settling. The single later proposal is checked after its recorded movement
at the original revision. No reference solution or scoring target goes
to the handler. The test invokes the combined tool directly, checks the
receipt and next observation, then replays each generated session on a
fresh native service.

The output includes `summary.json`, `context.json` and `traces/`. The
context comparison uses the same archived sequence for all projections
and excludes high-frequency samples that were already absent from model
responses. It measures serialized tool result bodies, excluding prompts,
tool call arguments, provider framing and transcript reuse.

The separate two-host gantry regression checks stale startup rejection,
unchanged live state during search, obstruction avoidance and a measured
endpoint. Neither test establishes that a live model will choose the
combined tool or complete a placement. That requires a separately approved
paired experiment.
