# Studio and standalone live rendering (#372)

Compared the viewer sources at [#389 on dev](https://github.com/Mapped-Assembly/FormaRust/commit/c8cd84b7b6959d43186bb0dc5a4f8cb585c265ce) with this change on a shared AMD EPYC 9V74 host, Chromium 158.0.8127.0, SwiftShader WebGL2, offline, 800 × 600 at DPR 1. Each workload ran baseline, candidate, candidate, baseline in separate pages. Three warm draws preceded each sample set. The tables pool both runs per version. Times include a one-pixel synchronous readback unless labeled submission. They are sensitive to software rasterization and host load.

| Per update | Baseline | Candidate |
|---|---:|---:|
| Studio camera, 1,024 boxes plus floor, color + shadow calls | 1 + 1 | 1 + 0 |
| Studio camera, triangles across passes | 90,200 | 12,300 |
| Studio camera, instance upload bytes | 77,900 | 0 |
| Studio one moved box, instance upload bytes | 77,900 | 76 |
| Live 256 boxes, color + shadow calls | 256 + 256 | 1 + 1 |
| Live triangles across passes | 6,144 | 6,144 |
| Live identical poses in a new frame, draws | 512 | 0 |

| Workload | Samples per version | Baseline p50 / p95 ms | Candidate p50 / p95 ms |
|---|---:|---:|---:|
| Studio camera | 24 | 352.25 / 586.58 | 93.05 / 291.09 |
| Live movement | 24 | 83.35 / 164.85 | 104.35 / 145.17 |
| Live movement, longer repeat | 72 | 80.60 / 148.54 | 84.80 / 169.92 |
| Live submission only, longer repeat | 72 | 4.80 / 13.46 | 0.90 / 4.24 |

Live CPU submission improved, but synchronized median time regressed in both comparisons. The longer repeat had mixed results by order. One live update uploads one 64-byte instance matrix. The baseline supplied separate uniforms per object, which the buffer counter excludes. The test alternates Studio isometric and top views. Live moves the first body 1 mm along X each update on a 16 × 16 grid of 10 mm boxes at 24 mm pitch. These are viewport measurements with generated frames. Simulation throughput, full exports, hardware GPUs and mobile devices remain unmeasured.

All seven Studio image pairs matched exactly in both orders, including motion, selection, zoom, restored detail and explosion. Both live captures (motion and picking) differed by one code value at one pixel out of 480,000 in every pair. The live comparison allows a maximum channel difference of one in at most 48 pixels for Float32 instancing. Reversed pose tests use 64 through 4,096 bodies with distinct rotations. CI runs the candidate assertions and saves images and counts. Run with a baseline for the paired pixel checks.

## Reproduce from the repository root

Use a checkout containing the baseline commit. Supply an existing Chromium executable with `--browser` if needed.

```sh
npm ci --prefix bindings/studio
python -m pip install playwright==1.62.0 numpy pillow
python -m playwright install chromium
python scripts/render372/run.py --base c8cd84b7b6959d43186bb0dc5a4f8cb585c265ce --samples 12
python scripts/render372/run.py --base c8cd84b7b6959d43186bb0dc5a4f8cb585c265ce --live-only --samples 36 --output target/live372
```

[first372.json](first372.json) and [live372.json](live372.json) contain the samples and image hashes. Times are rounded to four decimals. The second run adds submission timing. The runner bundles the viewport code with test instrumentation and omits worker startup.
