# CAD host parity · #175 P4

[Measured run](results.json) · [Independent STEP readings](reference.json) · [Predeclared limits](limits.json) · [Fixture definitions](../../../scripts/cad175/cases.py)

This benchmark covers the 13 pinned [P0 cases](../cases.json) and five independent controls. The two release examples call the same FormaRust compiler and Workbench API. Each host generates its own geometry from the input declaration. Neither host receives another host's exports or a prerecorded trajectory.

## Recorded results

[4a9c796](https://github.com/Mapped-Assembly/FormaRust/commit/4a9c796e862f273ce9ba070940c2ab81afff6568) passed all 18 checks on Linux x86-64 (AMD EPYC 9V74, Chromium 158). There were no unexpected failures or browser network attempts. The 12 geometry pairs agreed byte for byte across 12 STEP, 12 tree and 9 STL pairs. Both hosts gave identical volumes, bounds and all 48 sampled position/velocity pairs. The independent reader validated 24 STEP files. The five unsupported programs were rejected on both hosts.

At 200 ms the plate edit changed travel from 8.865517 to 8.898834 mm. The largest analytic discrepancy was the freeform part. Its STEP volume was 6,000 mm³, while the mesh used for dynamics gave 5,997.6574 mm³ (−0.039%). Its largest sampled displacement error was 0.00307 mm and speed error was 0.02109 mm/s. The largest relative preview volume error across all cases was 0.0714%.

| Case | Native CAD ms | WASM CAD ms | Native physics ms | WASM physics ms | Native peak MiB | Renderer peak MiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| box | 0.59 | 5.30 | 1.99 | 25.90 | 9.83 | 270.36 |
| translate | 0.67 | 6.70 | 0.98 | 22.60 | 9.67 | 267.48 |
| cylinder | 1.44 | 11.70 | 1.09 | 12.40 | 11.48 | 275.48 |
| table | 15.98 | 36.10 | 0.93 | 12.60 | 10.65 | 283.62 |
| union | 2.75 | 11.70 | 1.34 | 9.90 | 9.92 | 267.36 |
| plate v0 | 10.76 | 84.30 | 1.36 | 24.90 | 13.96 | 285.29 |
| plate v1 | 7.86 | 26.80 | 1.27 | 6.90 | 13.93 | 279.11 |
| pump cover | 31.52 | 94.10 | 1.01 | 9.80 | 27.62 | 269.04 |
| manifold | 21.38 | 64.80 | 0.90 | 17.20 | 16.74 | 261.40 |
| linear stage | 0.68 | 6.70 | 2.22 | 11.10 | 9.78 | 268.72 |
| assembly | 0.84 | 8.30 | 0.70 | 31.20 | 9.72 | 266.40 |
| freeform | 6.61 | 22.20 | 1.37 | 35.90 | 11.13 | 273.93 |
| Median time / highest RSS | 4.68 | 16.95 | 1.18 | 14.90 | 27.62 | 285.29 |

The native executable was 5,549,568 bytes plus 7,831,832 for the shared engine. The raw Rust and physics WASM modules were 3,434,158 and 5,915,142 bytes. The self-contained compressed HTML was 3,597,343 bytes. These packaging formats differ. Small disk size still incurred a substantial renderer memory cost.

## Geometry and motion controls

The seven positive P0 inputs cover a box, translation, cylinder, table, union and both #184 plates. The new cases use their own dimensions and hand-derived expectations.

| Holdout | Independent geometry control | Moving mass source |
| --- | --- | --- |
| Pump cover | 80 mm disk, 12 mm thick, one 20 mm bore and four 6 mm bolt holes. Volume 17,568π mm³. | Perforated disk |
| Linear stage | 100 × 20 × 6 rail and 22 × 24 × 10 carriage. Total 17,280 mm³. | Carriage only, 5,280 mm³ |
| Manifold | 96 × 44 × 24 block less an 80 × 14 × 4 plenum and three 10 mm ports through 20 mm of remaining stock. | Ported block |
| Freeform part | Quadratic tensor-product roof over 30 × 20 mm. A center control point raised by 18 mm adds 18/9 mm to mean height, giving 6,000 mm³. | Tessellated roof solid |
| Assembly | Two 8 × 16 × 30 feet and a 60 × 16 × 7 bridge. Total 14,400 mm³. | Three bodies moving together |

Each accepted CAD case exports STEP and its editable tree. The nine solid declarations additionally export binary STL. Direct Workbench stage, roof and assembly inputs bypass the solid worker and have no worker STL. Mesh and STL volumes are checked within 1%. STEP, tree and applicable STL hashes must match between hosts. Analytic volume and two bounding corners are checked separately. Every host's STEP file also goes through an isolated read-only topology, solid count, volume and bounds check. That reader verifies the file digest first and has no path to repair or replace model geometry.

The mechanical experiment measures translation under a spring. Both MuJoCo 4.1.0 engines independently advance 200 RK4 steps of 1 ms from rest. Density is 2,700 kg/m³. The scalar mass comes from each host's CAD result. A noncolliding box carries that mass on a horizontal slide. This deliberately isolates mass response and excludes contact geometry, rotary inertia, fluid behavior and internal assembly motion. No simulation runs on rejected geometry.

Use ω = √(k/m), x = 10(1 − cos(ωt)) mm and v = 10ω sin(ωt) mm/s. The harness checks position and velocity every 50 ms against the analytic mass and against the separate STEP reader's measured mass. Stiffness is fixed by stock class in N/m and recorded as `k`. A preliminary experiment scaling stiffness with mass obscured the effect of the plate edit. The recorded run uses the same 10 N/m spring for both plates. All tolerances remained unchanged.

## Publication and unsupported inputs

The native service tests exercise real filesystem versioning, branch edits, corrupted pins, restart and revert. The offline probe uses a **test-only IndexedDB store** for two generated aluminum plate versions. It rejects duplicate keys and engraving, reloads the page, verifies hashes and lineage, and regenerates all exports. This checks offline persistence separately from the service. Browser production publication, service transaction recovery in WASM and interchange of the two stores remain outside this benchmark. Their lifecycle times are not directly comparable.

Both compilers must reject engraving, spheres, a leading cut, 33 operations and unequal cylinder diameters. The [P0 operation inventory](../operations.json) retains unsupported contracts outside the fixture set. A passing run makes no claim of dependency retirement.

## Measurement protocol

The native example runs in a fresh Linux process per case. Each browser case uses a fresh Chromium instance, embedded gzip payloads and a local HTML file with offline networking. The runner fails on page errors, attempted HTTP(S) or WebSocket connections. The benchmark driver supplies input JSON through Playwright. There is no local server for the browser.

Each timing pair gives CAD and physics in milliseconds. The first invocation warms up the modules. The reported median uses the next five samples. CAD includes authoring, tree evaluation and export, plus browser binding transfer and parsing on WASM. Physics includes MJCF loading, stepping, sampling and disposal. Browser startup and engine initialization are excluded. Rejections have no physics workload. Short browser timings are subject to clock quantization. CI gates correctness and collects timings without a hardware-specific speed threshold.

Peak RSS uses Linux VmHWM for the native process and the largest renderer high-water mark in the isolated browser, including page loading. This excludes the browser parent and GPU processes. Native publication reports maximum child RSS across the test suite. Rust linear memory in the browser is recorded separately from renderer RSS. Package sizes cover the release probes and engines, excluding the driver, fixtures, OS libraries, browser installation and full product UI. The offline HTML includes both engines and JavaScript bindings with compressed payloads.

## Reproduction

Use Linux x86-64, stable Rust with the wasm32-unknown-unknown target, Node 22, Python 3.12 and two virtual environments. Run from the repository root. The [workflow](../../../.github/workflows/cad-parity.yml) runs the benchmark on pull requests to dev and main, then downloads exports on a separate reference runner.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.108 --locked
npm ci --prefix bindings/browser
python3 -m venv /tmp/p4-host
source /tmp/p4-host/bin/activate
pip install playwright==1.62.0 mujoco==4.1.0
playwright install --with-deps chromium
export MUJOCO_DYNAMIC_LINK_DIR="$(mktemp -d)"
lib=$(python -c 'import pathlib,mujoco; print(pathlib.Path(mujoco.__file__).parent / "libmujoco.so.4.1.0")')
ln -s "$lib" "$MUJOCO_DYNAMIC_LINK_DIR/libmujoco.so"
ln -s "$lib" "$MUJOCO_DYNAMIC_LINK_DIR/libmujoco.so.4.1.0"
bash scripts/cad175/run.sh
deactivate
python3 -m venv /tmp/p4-reference
/tmp/p4-reference/bin/pip install cadquery-ocp==7.8.1.1.post1
/tmp/p4-reference/bin/python scripts/cad175/reference.py
```

Set `CHROMIUM` to select an existing Chromium executable. Outputs go to `target/cad175/`. The tracked JSON files are a snapshot. The runner does not update them or the tolerances.
