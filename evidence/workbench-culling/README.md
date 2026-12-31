# Workbench offscreen culling · #372

The reference is the unmodified [Workbench viewport at c8cd84b](https://github.com/Mapped-Assembly/FormaRust/blob/c8cd84b7b6959d43186bb0dc5a4f8cb585c265ce/bindings/studio/workbench/view.js). The Rust #363 regression produced the diagnostic Pilot 01 stand pose at phase 0.08. The runner groups the 17,528 triangles by armor unit, converts each point to 100 × (x, −z, y) mm and fits the default isometric view at 800 × 600 CSS pixels.

## Results

The baseline processed all 17 parts and 17,528 triangles at every pan. Counts below are actual software mesh traversals or WebGL submissions after culling. Both backends produced the same counts at DPR 1 and 2. At 350 px all bounds still intersect the viewport.

| Renderer | Pan (px) | Before p50 / p95 (ms) | After p50 / p95 (ms) | Parts | Triangles |
|---|---:|---:|---:|---:|---:|
| software | 0 | 35.75 / 86.40 | 35.85 / 65.90 | 17 | 17,528 |
| software | 350 | 42.90 / 82.70 | 44.05 / 164.40 | 17 | 17,528 |
| software | 440 | 36.90 / 62.60 | 25.05 / 48.50 | 10 | 11,552 |
| software | 3000 | 34.80 / 49.60 | 0.10 / 0.30 | 0 | 0 |
| webgl2 | 0 | 54.00 / 134.50 | 53.80 / 154.10 | 17 | 17,528 |
| webgl2 | 350 | 52.85 / 181.00 | 51.95 / 141.40 | 17 | 17,528 |
| webgl2 | 440 | 33.80 / 102.90 | 32.45 / 90.30 | 10 | 11,552 |
| webgl2 | 3000 | 12.55 / 51.60 | 1.50 / 5.00 | 0 | 0 |

[Raw samples and fixture digest](samples.json) come from offline Chromium 158 on a shared AMD EPYC 9V74 host. Each DPR 1 row uses 96 draws per variant, alternating order after two warm draws per pan. Software times measure the draw call. SwiftShader WebGL2 times include a one-pixel synchronous readback. These timings vary with host load. No hardware GPU, mobile or simulation rates were measured.

Each backend and pixel density passed ten full-frame comparisons against its unculled reference, including the overlay, and 1,008 pick comparisons. The extra scene checks subpixel edge coverage, a translated preview, a Boolean mesh outside its collision box, a sheet, zoom, probe priority, vertical rejection and replacement of a mesh under the same ID. The armor returned to all 17 submissions with zero camera buffer uploads or deletions. CI compares the default viewport with culling disabled in the same build and asserts work counts and parity, without a timing threshold.

## Reproduce

Use a checkout containing the baseline commit. Set CHROMIUM to an existing browser path to use it instead of installing Chromium.

```sh
python -m pip install playwright==1.62.0
python -m playwright install chromium
export AEGIS363_OUT="$PWD/target/pose372"
cargo test --locked -p forma-core --test aegis363
git show c8cd84b7b6959d43186bb0dc5a4f8cb585c265ce:bindings/studio/workbench/view.js > target/reference-view.js
python scripts/verify-workbench-culling.py "$AEGIS363_OUT" --reference target/reference-view.js --samples 96
python scripts/verify-workbench-mesh.py
```
