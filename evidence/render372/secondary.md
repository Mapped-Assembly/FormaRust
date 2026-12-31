# M5 worker handoff and secondary rendering

[Raw samples](secondary.json) compare dev b6a9810 with this change in offline Chromium 158 on a shared AMD EPYC 9V74 host. The two runs list the baseline worker first and the candidate second. Each run also compares both renderers in alternating order. Times are observations on this host. CI checks invariants without imposing timing thresholds.

## Worker handoff

A main-thread listener held each ordinary preview for 65 ms before the host could accept it. Age measures time from worker post to listener entry, excluding that preview's own handling time. Peak counts previews posted and still waiting or being handled. Byte counts use UTF-8 JSON for all snapshot/frame pairs, excluding initialization assets, protocol metadata, acknowledgements and replies. They estimate payload volume, not structured-clone memory.

| Workload | Peak before → after | Previews | Median age (ms) | p95 age (ms) | Payload bytes |
|---|---:|---:|---:|---:|---:|
| 256 synthetic bodies | 20 → 1 | 29 → 8 | 630.2 → 0.5 | 1,180.5 → 0.8 | 615,860 → 246,349 |
| Rust WASM + MuJoCo slide | 24 → 1 | 33 → 7 | 736.6 → 0.4 | 1,425.8 → 1.5 | 39,822 → 11,418 |

Both variants use the same engine binaries. The slide finished at 0.656 simulated seconds and 39.981835 mm with identical final body poses, feedback and receipt. The synthetic worker produced four ordered receipts, an asset response and the same terminal pose. The one-preview limit applies to opted-in timer previews. Commands, new event reports, faults and terminal updates can still queue. A slow consumer intentionally sees fewer intermediate poses. The host acknowledges message acceptance, not display scanout.

## Secondary paths

At 1,080 × 640, the color and depth arrays require 5,529,600 bytes together. The material test counts backing array bytes, excluding temporary face arrays. Twenty draws including two shape changes allocated 110,592,000 bytes before and 16,588,800 after. Equal-size redraws allocated zero additional backing buffers. All pixels matched through empty frames, changing depth and a resize with equal pixel count.

The comparison chart draws two trials of 5,000 readings. Each seek still paints every stem and marker in order and recalculates its opacity. The cache retains 20,000 paths for this pair. All 14 seek images and readouts matched per run, including reverse seeks, camera and width changes, and swapped trials. Label measurements fell from 70 to 20. Rebuilding paths on a cache miss costs more than the previous immediate drawing loop.

| Draw or seek | Samples per version | Before p50 / p95 ms | After p50 / p95 ms |
|---|---:|---:|---:|
| Material, equal size after first draw | 30 | 9.10 / 31.20 | 2.60 / 16.00 |
| Chart, warm | 20 | 11.15 / 19.90 | 5.25 / 13.60 |
| Chart, first draw or invalidation | 8 | 24.10 / 91.20 | 42.70 / 394.80 |
| Chart, all seeks | 28 | 12.70 / 53.00 | 6.60 / 55.00 |

Times exclude pixel comparison. p95 uses nearest rank, so the eight-sample cold p95 is the maximum. Each chart series rebuilt at zero-based indices 0, 7, 10 and 12. The material summary uses indices 1–15. These are isolated Canvas 2D functions, not end-to-end animation rates.

## Reproduce

Use the repository toolchain with wasm32-unknown-unknown and wasm-bindgen-cli 0.2.108. Run from the repository root with the baseline commit available. The measured local run used a debug WASM build. CI uses its existing release build and compares cached output with forced cache misses.

```sh
npm ci --prefix bindings/browser
npm ci --prefix bindings/studio
python -m pip install playwright
python -m playwright install chromium
cargo build --locked -p forma-wasm --target wasm32-unknown-unknown
wasm-bindgen target/wasm32-unknown-unknown/debug/forma_wasm.wasm --target web --out-dir bindings/browser/pkg
node --test scripts/test-browser-worker.mjs
cargo test --locked -p forma-core --test html_replay
python scripts/render372/secondary.py --real --base b6a9810683c7999508ad5e356863dcff83798daf
```
