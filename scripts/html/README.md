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
