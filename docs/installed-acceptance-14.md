# #14 installed acceptance — Linux/WSL2 candidate

## Tested artifact

- FormaRust: `41213ea7f18cde4751c4479b67825a82859d8eaa`
- OpenIndustries: `a9922160d3cc319d51690c6d2fdf454073e18360`
- OpenForma wheel source: `a6256c2386ef33f5e87fa159b10af553f209f91d`
  (unpublished candidate built with the existing 0.4.5 version)
- Python 3.12.3, Node 22.23.5, native MuJoCo 3.3.7, WASM MuJoCo 4.1.0,
  wasm-bindgen 0.2.108; Ubuntu 24.04 userspace under WSL2.
- Archive: `forma-workspace-linux-x86_64.tar.gz`, 626,638,324 bytes.
- SHA-256: `6d12aa783fa0963c689ab6a452fda9d75ae64f8e8d0a4b4ac233841ebacccd68`.
- Rust WASM SHA-256:
  `3b91bc21fd18bf2da45ee5720d4607b234039a8940f7b98f9fd19d02fbedf9dc`.

The archive contains the native executable, relative-path-resolved MuJoCo shared
library, production dashboard with WASM/worker assets, exact headless binding,
Node/MCP, fixtures including EcoIR, offline wheels, existing bootstrap/launcher,
licenses and a manifest hashing 42 runtime/UI files.

## Acceptance matrix

All execution below used extracted artifacts. CLI and dashboard suites each used
fresh temporary installations/workspaces outside repository checkouts.

| # | Requirement | Linux/WSL2 result |
|---|---|---|
| 1 | Installation through public CLI | PASS candidate wheel and `forma install/start`; updated public release not published |
| 2 | Version-specific manifest | PASS installed package resolves OpenForma `openforma-v0.4.5/workspace.json` |
| 3 | Archive checksum | PASS correct archive accepted; incorrect checksum rejected without pin |
| 4 | Automatic acquisition | PASS fresh component cache populated through CLI |
| 5 | Startup / endpoint propagation | PASS authoritative service identity and launcher dashboard URL |
| 6 | Dashboard connectivity | PASS Chromium automatically connects |
| 7 | Native CAD generation/publication | PASS declarative workpiece generation and asset publication |
| 8 | MCP / authoritative editing | PASS real MCP snapshot/save, read-only rejection, dashboard revisioned edit |
| 9 | Save/shutdown/restart | PASS exact scene reopened, edited position retained, fresh session identity |
| 10 | Occupied port | PASS explicit occupied port fails; subsequent dynamic-port startup succeeds |
| 11 | Owned-process cleanup | PASS launcher exits, owned endpoints close, unrelated listener survives; duplicate/failed startup checks |
| 12 | Native MuJoCo execution | PASS standalone extracted binary without OpenForma HTTP or `LD_LIBRARY_PATH` |
| 13 | Browser WASM execution | PASS packaged worker/assets, no runtime API calls or external asset acquisition |
| 14 | Native/WASM receipts/results | PASS declared action gates, receipt identities/positions and observation keys; numerical limitation below |
| 15 | Collision / impossible feedback | PASS both fail without forbidden later receipts |
| 16 | Multi-axis indexing cell | PASS three existing regression actions on all hosts |
| 17 | EcoIR water/tracer | PASS installed CLI and HTTP results equal |
| 18 | Offline cached restart | PASS manifest removed, offline wheels/cache reused |

Additional checks: 6 OpenForma workspace tests, 3 OI native-view projection tests,
production and SDK builds, and fresh packed-npm-consumer acceptance passed.

### Physical evidence

| Case | Native | Headless WASM / Chromium |
|---|---|---|
| Slide | completed, 39.9818346873 mm, `move` receipt | same |
| Indexing cell | `index`, `transfer`, `return`; final −29.975400908° / 0.004832231 mm | same |
| Impossible feedback | faulted; only `index`; transfer observed ~70 mm, never required 200 mm | same |
| Collision | faulted at 10.587540146 mm; zero receipts | faulted at 10.296136355 mm; zero receipts |

Native and WASM use the same Rust execution core, but the existing MuJoCo engine
versions differ. Contact equilibria are **not numerically identical**. The original
collision regression's `<12 mm`, positive penetration and zero-receipt conditions
are preserved. No completion tolerance, physical constraint or runtime timeout was
relaxed. Strict cross-engine numerical identity remains outside this acceptance.

## Reproduction and evidence

```sh
python scripts/installed-distribution-test.py ARCHIVE
FORMA_INSTALLED_BUNDLE=/absolute/extracted/forma-demo node scripts/test-execution.mjs
# From the OI test harness; the app/service itself runs from the extracted archive:
FORMA_WORKSPACE_ARCHIVE=/absolute/ARCHIVE \
FORMA_EXECUTION_TEST=/absolute/FormaRust/scripts/test-execution.mjs \
node scripts/installed-workspace-test.mjs
```

Local evidence: `/tmp/forma14-acceptance/evidence/` and
`/tmp/forma14-build/OpenIndustries/test-results/installed-workspace/`.
The latter includes `physical-execution.json`, `result.json`, per-case reports,
physical screenshots, empty-start and reopened-workpiece screenshots.
Copies are retained under the session's `runtime-integration/evidence/`.

PRs: [FormaRust #47](https://github.com/Mapped-Assembly/FormaRust/pull/47),
[OI #157](https://github.com/Mapped-Assembly/OpenIndustries/pull/157),
[OpenForma #114](https://github.com/Mapped-Assembly/OpenForma/pull/114).
Release validation and uploaded evidence:
https://github.com/Mapped-Assembly/OpenForma/actions/runs/47697827807 .

## Remaining gates

Linux and Windows release validation subsequently passed in
https://github.com/Mapped-Assembly/OpenForma/actions/runs/47698632495 .
This run used OpenForma `f2145c76ba74b029c7fa93fb23b8ed4b68a9c1d2`,
pinning FormaRust `11ffeb92becd4c8e3ffa13ee46258b8a0f0e4e7f` and the OI revision
above. Both platform jobs passed packaging and installed CLI/MCP and browser
acceptance. Windows Git Bash discovery now handles the runner's Git layout.
These are separate CI artifacts, not the locally hashed archive above.
The publication jobs were skipped.

Companion PR review/approval and an authorized later OpenForma release are still
required. Published 0.4.5 assets have not been replaced. The tested candidate uses
the real public CLI with an explicitly selected local manifest; it does not prove
that the unchanged public default now downloads this candidate. #14 remains open.
