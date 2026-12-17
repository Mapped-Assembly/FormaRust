# Experimental live HTML target

Use Linux, stable Rust, Python 3.12, Playwright, Chromium and a Forma
bundle built from this checkout with MuJoCo 4.1.0 on both hosts.
The bundle must include bin/forma-service, runtime, manifest.json and MuJoCo notices.
Use trusted projects and runtimes only. Native preflight runs the simulated task.

    cargo build --locked -p forma-core --example html_manifest
    export VALIDATOR="$PWD/target/debug/examples/html_manifest"
    python scripts/html/build.py --validator "$VALIDATOR" --bundle "$BUNDLE" --output cell.html fixtures/indexing-cell fixtures/runtime-slide
    python scripts/html/verify.py "$BUNDLE" "$VALIDATOR" "$CHROMIUM" out
    python scripts/html/contact_probe.py

Set BUNDLE to the installed bundle root and CHROMIUM to a browser executable.
The final probe requires Python mujoco 4.1.0. Open the generated file directly
in Chromium. Select a machine, run, pause, resume or reset. The blocked case
is created by verify.py from the indexing cell in scripts/test-execution.mjs.

The experimental v1 manifest covers live v1 machine packages with a pinned
configuration, task, MJCF, explicit timestep and declared assets. It hashes a
sorted map of relative paths to SHA-256 digests. Neutral coordinates are in
declared units. Time is in simulation seconds. There is no stochastic seed or
recording. Browser glue depends on this bundle's module layout. The viewer is
an axis monitor. No general scene renderer, agent mode or installed CLI yet.

Verification builds twice, rejects missing models, runs offline at 390x844,
checks pause and reset, and compares receipts, time and final positions.
The parity test deliberately exits nonzero after writing evidence when any
position differs by 0.2 declared units or more. The original 3.3.7 native and
4.1.0 WASM engines differed by 0.47848 mm under sustained contact. With both
on 4.1.0 the feed settles at 10.48304 mm in both runs. Both fault after
indexing and suppress return. The independent Python probe checks steady
contact only.

## Ten-carton verification (#124)

Run the headless suite from the repository root with the installed MuJoCo
service and the same Python dependencies as verify_workcell.py. The shared
fixture imports Playwright, but this command launches no browser.

```sh
python scripts/html/verify_physical.py "$BUNDLE/bin/forma-service" dist/parity/physical
```

Each run starts a deterministic 2 ms MuJoCo world with ten free cartons,
independent pushers and one clearance option per lane. The paired fixture
uses 1.5 N forward thrust, up to 8 N braking and servo kv 12 so each carton
can coast clear of the face. These are simulation parameters, uncalibrated
against hardware. The original workcell keeps its original drive settings.

Rust requires 180 ms continuously inside the dock bounds (120–126 mm along
the stroke, within 3 mm of lane center, height 13–17 mm), travel of at least
90 mm, speed at most 5 mm/s, angular speed at most 0.1 rad/s, bed force at
least 0.70 N for the 80 g load and zero pusher contact force. The audit also
checks separation at receipt and at the final sample. Dispatch after the
dock is virtual. A held reservation records the last committed location.
Use measured coordinates to reconcile a stranded load.

| Trial | Intervention | Expected physical receipts |
| --- | --- | --- |
| open | All barriers outside the stroke | 10 |
| clear | Move one barrier into the path | 10 after a measured stall and lift |
| jam | Limit that lift to 0.001 N | 9 after one unsuccessful retry |
| miss | Raise one pusher above its carton on the open line | 9 without a lift command |
| cancel | Interrupt the clear trial at 2400 ms | 9 with reconciliation required |

Repeat interventions on lanes 2 and 9. Each attempt has a 3.5 s budget.
The native execute option `--cancel-after-ms MS` accepts positive multiples
of the 20 ms host advance interval. Cancellation emits a terminal report
and exits 1. This tests controlled interruption, without crash recovery or
checkpoint restore. Each trial directory retains pinned inputs, the raw
report, stderr and a per-carton table. The audit mutates a copy of the
open report to test rejection of missing, duplicate, stale, unsupported,
still-loaded or misattributed evidence. These checks never write inventory.
