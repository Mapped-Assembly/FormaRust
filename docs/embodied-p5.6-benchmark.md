# P5.6 — planning-enabled autonomous comparison

The protocol and evidence are in `evidence/embodied-p5.6/`. This experiment
uses the merged P5.5 Goose planner and P5.3 V3 `hold-2n` policy, on the
original P5 seeds 5101–5112. It does not change runtime physics or scoring.

## Preparation and physical preflight

Use the existing native MuJoCo 3.3.7 setup, Python MuJoCo and Pillow for rendering,
and Rust 1.95 for Goose. Set `MUJOCO_DYNAMIC_LINK_DIR`, `LD_LIBRARY_PATH`,
and optionally `CARGO_TARGET_DIR`; activate the Python environment. The
credential-free build and regression wrappers are:

```sh
bash scripts/p56-build.sh
bash scripts/p56-checks.sh
```

Choose a **new** evidence root (`RUN`) and the actual built binaries (`BIN`,
`AGENT`). Keep the original evidence directories unchanged.

```sh
python scripts/prepare-embodied-p56.py "$RUN/prepared"
python scripts/verify-embodied-p56.py "$BIN" "$RUN/prepared/A" "$RUN/references/A-01"
python scripts/verify-embodied-p56.py "$BIN" "$RUN/prepared/B" "$RUN/references/B-01"
```

Preparation restores every frozen fixture byte against its original hash,
using existing content-addressed P5.3 blobs for omitted assets. The B helper
audits all non-policy fields and copies the original hidden goals and objective.
No scene generation from new random draws is used.

Reference attempts use the existing independent client, not the Goose agent.
Its task coordinates never enter inference context. Reference closure/lift
alone is insufficient: the full original placement evaluator must pass.
Keep failures in distinct directories. `--seed` and `--align-yaw` expose the
existing reference client's diagnostic options. `--min-seed` can continue a
batch interrupted by an external timeout without replacing completed attempts;
`--audit-only` evaluates and replays its existing recordings.

```sh
python scripts/run-embodied-p56.py "$RUN" "$BIN" "$AGENT" --freeze-only
```

Freezing refuses to proceed without a matching, independently evaluated and
deterministically replayed feasibility recording for every seed of both cohorts.
It pins runtime/agent hashes and the prepared manifests.

## Autonomous execution

Obtain a fresh operator allocation for any reproduction. The historical P5.6
approval was **USD 15 total**, not USD 15 per cohort. The wrapper accepts exactly
that allocation, starts A with USD 7.50 and makes the unspent combined balance
available to B. It uses the existing P5 runner and its reserve/cancellation
monitor. Unreported usage stops the next cohort. Existing output directories
cannot be overwritten or silently resumed.

With locally configured `OPENAI_API_KEY`:

```sh
python scripts/run-embodied-p56.py "$RUN" "$BIN" "$AGENT" \
  --allow-live-inference --approved-total-usd 15
```

The wrapper pins `FORMA_REASONING_MODEL=gpt-5.5`; session limits remain those
in the merged generic Goose agent. Independent evaluation and replay execute
after each attempted session, including unsuccessful sessions.

### Recorded monitor interruption and continuation

The first actual run encountered an `OSError(61)` journal-read failure on the
WSL-mounted filesystem. The old runner returned without reaping its child.
That child was explicitly interrupted; its finalized session, failed evaluation
and successful replay are preserved alongside the earlier empty-file audit.
One prepared provider request has no usage record.

The operator then explicitly approved reserving USD 2 **inside the same USD 15
total** and continuing the 23 unattempted seeds. A/5101 was not retried.
`run-embodied-p5.py` now stops and reaps the child if its monitor fails; its
regression test injects that read error. The runtime, agent, fixture hashes,
physical guards, limits and scoring are unchanged.

`continue-embodied-p56.py` implements this specific, recorded continuation:
it requires a new Linux-native workspace, validates the frozen binaries and
fixtures, charges the existing metered usage plus the USD 2 reserve, and stops
on a new usage gap. This approval is historical, not permission to reproduce
paid inference. `publish-embodied-p56-continuation.py` copies completed evidence
into the evidence tree and creates `cohort-summary.json` without replacing the
initial interrupted cohort's `summary.json`.

A/5102 subsequently hit its external cost allocation during an in-flight
request. A second explicit approval raised the missing-usage reserve to USD 4
inside the same USD 15 total and authorized an optional request-boundary gate
in Goose for the remaining 22 seeds. The gate accounts for cached tokens and
reprices the full session at the documented long-context rates. It stops before
incrementing the next inference count; it never changes planning or physical
execution rules. Set `--budget-at-request-boundary` only with a binary supporting
`FORMA_INFERENCE_ALLOCATION_USD`. One completed response may cross the allocation;
this still is not a hard billing cap. Existing wall/time/token guards remain.

The second continuation uses `--continuation-round 2` and
`--approved-missing-usage-reserve-usd 4`, with a separately recorded agent hash.
Both interrupted A trials remain in the denominator. Its published aggregate
preserves the earlier cohort views under `continuation-2/`.

## Reporting and archival

```sh
python scripts/render-embodied-p5.py "$RUN/live-A"
python scripts/render-embodied-p5.py "$RUN/live-B"
python scripts/report-embodied-p56.py "$RUN"
python scripts/verify-embodied-p56-evidence.py "$RUN"
python scripts/archive-embodied-p56.py "$RUN"
```

The archive tool requires a root named `embodied-p5.6`, compresses recordings
losslessly, verifies decompression before removing each uncompressed working
copy, and records original byte hashes. It does not touch baseline evidence.
Before replaying archived sessions, decompress them into a separate working
directory. Restore fixtures with `prepare-embodied-p56.py` there, then run
`evaluate-embodied-session.py` and `replay-embodied-session.py` against the
corresponding goal and fixture, using the recorded runtime version.

The report separates strict completion, measured physical completion,
deterministic replay, completed closure, retained lift, grasp recovery and
replanned-step completion. Loss of contact, slip and controller loss remain
distinct. Unavailable telemetry is not evidence of successful retention.
No reference session is counted as autonomous evidence.
