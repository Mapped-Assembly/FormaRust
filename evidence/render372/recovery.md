# Offline rendering recovery · #372 M6

Run from a checkout with the native MuJoCo service, Studio dependencies, browser WASM packages, notices and Playwright Chromium installed as in the shared execution workflow. Use a fresh projects output directory. Set CHROME_PATH for a custom Chromium executable.

```sh
bash scripts/build-studio.sh target/agent-studio.html
python scripts/portability/verify_projects.py target/debug/forma-service target/live-kit target/projects
python scripts/portability/verify_render_recovery.py target/agent-studio.html target/projects
python scripts/verify-workbench-mesh.py
python scripts/verify-studio-transforms.py
```

The first verifier runs four projects with native MuJoCo, a renderer-free worker and exported HTML with Three.js. The recovery verifier uses two of those generated archives and the corresponding standalone exports. It runs offline in fresh Chromium sessions with WebGL disabled and with SwiftShader. It forces loss using WEBGL_lose_context while paused, changes the camera in software, resumes the solver, then requests restoration after observing tick advancement. A restored canvas must submit new GL draws without errors. The original simulation worker must survive until the user explicitly opens a save.

## Local controls

Linux, Chromium 158.0.8127.0, MuJoCo 4.1.0, debug WASM, DPR 1. The CI comparison uses the native bytes generated in that run. Local hashes identify the tested artifacts.

| Project | Physical result | Tick | Native final .forma.zip SHA-256 |
|---|---|---:|---|
| Yard | Accepted, transfer reconciled | 878 | `8b9c3d435f9fdfefd2782b1470e8eeb65d32f8851f4a10a9071c65db949ea713` |
| Rotary | Stop contacted, motion timed out | 1501 | `b496d08ba4e4166f9451e266596410b21fe96635ceedba31eff0dd83ef7ec025` |

Studio and live HTML must match native terminal feedback and save bytes, including after reopening. The page lifecycle check dispatches persisted and non-persisted pagehide events and counts worker terminations. Workbench generates a bearing, exports STEP in software, closes and reopens the editor and uses Simulate. Both runs must produce identical STEP bytes and complete worker snapshots including all four receipts. Workbench mesh CI separately checks edited geometry, picking, buffer deletion and restoration.

The software path uses the existing depth rasterizer with flat shading. It omits WebGL shadow maps and reflections. Studio keeps a CPU copy of the packed mesh for fallback and restoration. These tests cover application continuity and simulation parity. Hardware driver resets, mobile performance, photometric parity and fleet capacity remain separate measurements.
