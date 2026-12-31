# World capacity on a software renderer (#372)

**No tested population sustained 30 or 60 FPS.** The complete Aegis 17 application
averaged 27.55 FPS at 16 drones. The FormaRust viewer cleared 30 FPS on average
at 16 and 32 with simplified geometry, but missed the frame deadline too often.
There are no measurements below 16. These results apply to a shared Linux AMD
EPYC 9V74 host running offline Chromium 158.0.8127.0 at DPR 1. A physical GPU
and phone remain untested. The benchmark changes no production settings.

## Two workloads

Aegis 17 ships its own renderer. Updating FormaRust leaves that path unchanged.
The full control runs its original simulation and software drawing loop with WebGL
disabled, Pilot 01 follow camera, 34 halves and a 1126 × 634 surface in a
1280 × 720 window. The harness expands the population limit and gives additional
drones distinct staging positions. All drones have independent MuJoCo state
and flight updates. Six have assignments at tick 90. Population measures world
size, not simultaneous installations.

| Drones | Full FPS | Ticks/s | Frame p50 / p95 ms | Physics / draw median ms | WASM MiB |
|---:|---:|---:|---:|---:|---:|
|16|27.55|44.38|25.8 / 71.2|1.4 / 16.3|251.5|
|32|21.75|43.77|35.3 / 92.3|3.4 / 24.0|521.6|
|64|12.22|43.08|69.4 / 154.3|10.3 / 48.6|942.0|
|128|6.61|36.18|139.05 / 255.2|33.05 / 93.15|1786.6|
|256 default|allocation failed|—|—|—|—|
|256 reduced|3.25|19.02|293.85 / 407.1|96.9 / 168.15|150.9|

At 256 the original 13 MiB arena per gripper exhausted the 2 GiB WASM limit
after 154 allocations. The separate reduced run uses 256 KiB per gripper.
This only demonstrates feasibility for the measured workload. WASM bytes
describe linear memory. The raw runs also include sampled JS heap and Linux
renderer process peak RSS where available, including startup and earlier resets.

The paired test drives the production live HTML viewport from the same live
Aegis solver with one 100 mm cube per drone, a fixed fitted 800 × 600 camera,
WebGL2 SwiftShader and synchronous pixel readback. It isolates pose updates and
rendering, excluding the worker, detailed meshes and suit. Both versions use
the same installed dependencies. A is [#389](https://github.com/Mapped-Assembly/FormaRust/pull/389)
(`c8cd84b7b6959d43186bb0dc5a4f8cb585c265ce`), B is dev after #394
(`e92ecc1def5675a1db6bc6dfc7e70963f8d3a3c3`). Each cell shows A → B.

| Drones | FPS | Ticks/s | Frame p50 ms | Frame p95 ms | Median calls across passes |
|---:|---:|---:|---:|---:|---:|
|16|30.89 → 34.29|43.78 → 42.09|23.9 → 22.9|76.7 → 44.0|27 → 2|
|32|30.76 → 32.35|44.24 → 44.89|29.3 → 28.1|54.3 → 51.1|64 → 2|
|64|26.94 → 24.31|44.49 → 44.74|31.8 → 37.15|68.8 → 74.8|128 → 2|
|128|18.30 → 17.81|44.95 → 43.73|46.15 → 47.95|99.0 → 125.7|256 → 2|
|256 reduced|5.04 → 7.76|28.15 → 36.41|158.5 → 106.55|427.2 → 223.1|512 → 2|

At 256, median CPU submission fell from 6.3 to 1.35 ms for 6,144 triangles
across color and shadow. Total throughput fell at 64 and 128. Shared-host
variance is high. Treat differences as observations. See [individual runs](fleet/summary.json).

## Qualification and correctness

Three full resets or four paired runs (ABBA, fresh documents), 1.1 s warmup
and at least 5 s measured per run. The harness uses actual animation callback
intervals with a 130 ms simulation catch-up cap. Pooled FPS divides draws by
total elapsed time including idle callbacks. Frame intervals include stalls.
For this study **each repeat** must meet mean target FPS, nearest-rank p95
≤ 33.33 ms or 16.67 ms respectively, and ≥ 44.5 simulation ticks/s (45 nominal).
Paired results also require visual parity. At 45 Hz a viewer drawing only new
poses cannot deliver 60 unique poses/s without interpolation or a higher tick rate.

- Across ABBA, 90 fixed ticks matched per population including roots, joints,
  assignments, cargo, locks, distance queries and work counters. Independent
  reduced-arena replays matched the same digests. The first tick performs
  5 × N × (N−1) broad checks. Investigate that cost alongside memory.
- Seven samples per population (ticks 0 through 90 every 15) check transforms
  and both passes. Picking returned unit-0 at tick 90 throughout. Public
  replay checks both gripper tips against MuJoCo kinematics within 1e-9.
  All 70 paired PNG hashes reproduced locally from the numeric fixtures.
- The #390 bound is ≤ 48 changed pixels and ≤ 1 channel value. 16 and 32
  were exact, 64 and 128 differed by at most two pixels by one value.
  **256 reduced fails** at ticks 15, 30 and 75 (1, 2, 1 pixels with maximum
  deltas 16, 49, 50). [Six PNGs and all hashes](fleet/) preserve the failures.
- A separate [live HTML export control](fleet/export.json) used the clear
  rotary world, identical WASM and two viewer/worker versions. Resume, orbit
  and save ended at tick 475 with identical native ZIP SHA-256
  `5c4b03649ec2d1dca046290dd870f3b96ca1690395a004bf28d77e94fd8e7587`.

## Reproduce

From a full clone with the baseline commit available, use Node 22 and Python 3.12.
Set CHROMIUM to override Playwright's browser.

```sh
npm ci --prefix bindings/browser
npm ci --prefix bindings/studio
pip install playwright==1.62.0 numpy pillow
playwright install chromium
python scripts/render372/replay.py --base c8cd84b7b6959d43186bb0dc5a4f8cb585c265ce --out target/render372/fleet
python scripts/render372/report.py evidence/render372/fleet
```

CI replays the current viewer from numeric fixtures without historical git
objects or timing thresholds. It checks kinematics, poses, submissions and
picking and emits images. The report reads recorded comparisons. Add
`--strict` to exit nonzero for the known image failures.

For live timings set AEGIS to the original standalone Aegis 17 HTML (external,
SHA-256 `2484cfe6d5f93f67b0e3008d55b84f26e131d354d64e5d012ec1949e92555ad6`).
Capture regenerates the tracked numeric fixtures after checking the solver trace.

```sh
python scripts/render372/capacity.py full --aegis "$AEGIS"
python scripts/render372/capacity.py pair --aegis "$AEGIS"
python scripts/render372/report.py target/fleet
python scripts/render372/replay.py --capture "$AEGIS"
```

For the independent export control build the debug forma-service with MuJoCo,
browser WASM and target/studio-licenses as in the shared execution workflow,
then run `python scripts/render372/export.py` with libmujoco available.

Raw row order in [fleet](fleet/) is interval ms, ticks, physics ms, draw ms,
color or software mesh calls, combined triangles, submitted roots, shadow calls,
CPU submit ms (null for software), moving, assigned, carrying, exact queries,
broad checks and flight updates. Use within-run differences for cumulative
counters. Early full captures accumulated flight and broad counts across resets.
