# Local feedback programs for Goose

First experimental slice of [#102](https://github.com/Mapped-Assembly/FormaRust/issues/102).
Built on the guarded closure checks in #101. The default runner is unchanged.
To enable the experimental `program` tool for generic Goose sessions, the host
sets `FORMA_SKILL_DIR` to a dedicated private directory. Start with an empty
directory. Do not share a writable directory across trust boundaries. A saved
program is unverified and should be inspected before use.

## Offline reproduction

Use the native Rust and MuJoCo 4.1.0 environment from the Goose CI workflow.
From the repository root on Linux, with the MuJoCo dynamic library available
at build and runtime, run the following commands.

```bash
set -eu
work=$(mktemp -d)
cargo build --locked -p forma-service --features mujoco
cargo build --locked --manifest-path spikes/goose/Cargo.toml --bin live_reasoning
cargo test --locked --manifest-path spikes/goose/Cargo.toml
python scripts/prepare-trajectory-validation.py "$work/planning"
python scripts/prepare-embodied-p56.py "$work/so101" --workspace-example
export FORMA_TEST_BINARY="$PWD/target/debug/forma-service"
export FORMA_TRAJECTORY_FIXTURE="$work/planning/fixtures/gantry-obstacle"
FORMA_SKILL_DIR="$work/mock" cargo test --locked --manifest-path spikes/goose/Cargo.toml --bin live_reasoning offline_program_authoring -- --ignored
python scripts/check-agent-programs.py spikes/goose/target/debug/live_reasoning \
    "$FORMA_TEST_BINARY" "$work/planning/fixtures" "$work/so101/fixture" "$work/results"
```

The mock provider submits a two-wait program via Goose, inspects its hash and
saves the source. The separate native test starts with an empty directory and
uses synthetic test source. It runs a target-tracking program on a gantry with
an obstacle, saves the source, restarts the process and uses its hash on an
unobstructed gantry. The observations drive a different number of motion
requests. A third process reuses that hash on a simulated SO-101 with different
target coordinates. Every run uses the independent TCP position evaluator
with 1 mm tolerance and replays ordered native operations in a fresh process.
The test generates its own source outside the agent and never populates the
live agent's directory. The experiment only tests motion and reuse.

## Host and program contract

The CLI takes `--program-only BINARY PACKAGE OBSERVATION JOB.json [--save-trial]`.
It creates no provider. The job carries the same fields as the Goose tool.
Use `trial` with JSON-encoded source and inputs, or `run` with a saved SHA-256
and JSON-encoded inputs. The optional flag persists a completed trial as an
unverified candidate. Inspect the session JSON even on failure. A successful
process exit indicates completion of the observation protocol. Always score
the physical goal independently.

Goose can call `list` to discover saved names and hashes, `inspect` for source,
`trial` to run new source, `save` for a completed trial in this session and
`run` for a pinned version. Source is immutable by hash. Subprograms use
`call` with a pinned hash and typed inputs. The host rechecks content on load.
The first 256 directory entries are scanned for discovery.

The experimental version 1 language uses JSON with typed scalar inputs,
a scalar output, a body and a result expression. `set`, `if`, `require`,
`repeat`, `call` and `tool` are the only statements. Scalar JSON pointers
read from inputs, local variables, the latest scoped snapshot and the latest
tool response. Calculations support numeric arithmetic, equality and ordering.
See the tool schema and contract in `spikes/goose/src/bin/live_reasoning/programs.rs`.
The format avoids executing host code, requires no additional interpreter,
and preserves exact submitted source for replay. The tradeoff is verbose
source and limited data types. Portability beyond the native runner remains
untested.

The interpreter limits each source to 16 KiB, inputs to 4 KiB, repeat counts
to 32, execution depth to 12 and session instructions to 512. Nested programs
share existing tool, preview, action and deadline limits. Only allowlisted
Goose operations are exposed. The runtime takes fresh snapshots at entry
and after mutations. Rejected motion stops the program with source context.
A pending workspace control interrupts at a statement boundary. The first
physical fault remains terminal. No program can reset the scene or call
the evaluator. Replay verifies native operations and observations. The
timeline also records source, inputs, branches, hashes and outputs.

## Evidence still needed

Live authorship, retained lifting, placement, transfer to withheld scenes,
automated regression-based promotion and selective repair, adversarial
isolation review, hard process memory limits and matched cost comparisons
remain open. The test does not estimate savings from paid inference.

## Experiment integration

When the actual tool list includes `program`, the generic system prompt
encourages local calculations, candidate evaluation, feedback branches and
multiple authorized actions per invocation. Mandatory post-action observations
remain inside the interpreter. No machine-specific strategy is added.

With the existing private `FORMA_SESSION_JOURNAL` enabled, journal records
include monotonic elapsed seconds. An `inference_request` event captures the
prepared system prompt and actual tool schemas, without adding conversation
content. Existing usage records can be joined to those boundaries to measure
request-to-usage latency (including local integration overhead, not pure
provider compute). Program execution start/end events and `elapsed_s` in the
program result measure local invocation duration. Native request/response
records share the same clock. These additions do not alter physical execution
or request-boundary budgets.

The offline authoring contract additionally verifies a scripted failed trial,
revision, save, list, inspect and run through the real Goose tool loop. Set
`FORMA_PROGRAM_CONTRACT` to retain the schema/prompt received by its mock
provider. This is a synthetic infrastructure test, not independent model
authorship or evidence of manipulation success.
