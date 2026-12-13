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

## Reporting and archival

```sh
python scripts/render-embodied-p5.py "$RUN/live-A"
python scripts/render-embodied-p5.py "$RUN/live-B"
python scripts/report-embodied-p56.py "$RUN"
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
