# What the first transfer line proved

The [demo catalog](demo-catalog.md) extends this baseline across the #126 migration.

[Issue #124](https://github.com/Mapped-Assembly/FormaRust/issues/124) asks
whether ten dispatches mean ten cartons physically arrived. In the original
recovery case, **one carton moved in MuJoCo and nine bypassed the shuttle**.
All ten dispatches to the truck were virtual. The [frozen protocol](physical-protocol.md)
keeps this regression separate from the later ten-body test.

## Rerun of the original experiment

The historical [#123 merge](https://github.com/Mapped-Assembly/FormaRust/commit/3585b342e7276a7480e0dcf1219c524800d17112)
was rebuilt from source on Linux. Its original verifier ran all six trials
natively and again in offline Chromium. Each pair produced identical factory
records. Terminal X agreed on the two hosts in every case. The browser ran
live physics, including pause, resume and reset.

| Trial | Physical outcome | Solver stop (ms) | Final X (mm) | Virtual bypasses | Total dispatches |
| --- | --- | ---: | ---: | ---: | ---: |
| Clear path | Settled | 1,896 | 122.898 | 0 | 1 |
| Fixed stop | Held | 3,502 | 65.644 | 0 | 0 |
| Miss | Held | 3,502 | 28.000 | 0 | 0 |
| Movable barrier | Settled after lift | 5,150 | 123.006 | 9 | 10 |
| Jam | Held after attempted lift | 7,004 | 65.000 | 9 | 9 |
| Miss with lift available | Held without lift | 3,502 | 28.000 | 9 | 9 |

At 3,502 ms both obstructed lift trials measured approximately 8 N of carton
contact with the barrier. The controller requested 50 mm of lift in both.
Only the movable barrier let the carton reach the dock. Its virtual dispatch
followed at 5,500 ms. The jam retained the carton reservation. The infeed
ledger entry is the last confirmed station, even when X shows a stranded
carton. The 2 ms step and accumulated floating-point time explain the extra
step at the timeout boundary.

The clear trial still measured **0.101751 N of pusher force** at completion.
Neither historical success proves sustained release. The two accepted
transfers and four failed transfers account for all six physical cartons.
The four failures are also the four unresolved reservations. Across the six
independent runs there are 27 additional virtual-only cartons and 29 virtual
dispatches. The two hosts are independent checks of the same trials.

- [Per-carton evidence](../fixtures/physical124/cartons.csv) lists all 33
  opening cartons. Blank measurements mean the operation did not run or the
  item had no physics body. Terminal forces are native samples. A missing
  contact pair means zero only with complete telemetry and known geometries.
- [Raw native and browser reports](../fixtures/physical124/transfer-results.json.gz)
  retain receipts, failed feedback, recovery decisions and ledger history.
  [Build record](../fixtures/physical124/source.json) pins the exact source,
  engines and SHA-256 of the decompressed report. The CSV run digest binds
  the task and package. Repeating a trial can reproduce the same digest.

## Reproduce the results

From the current checkout, use Python 3.12 with Playwright installed.
Review the archived run without launching a browser.

```sh
out=$(mktemp -d)
python scripts/html/audit_transfer.py fixtures/physical124/transfer-results.json.gz "$out/cartons.csv"
diff -u fixtures/physical124/cartons.csv "$out/cartons.csv"
```

For a fresh run, use Linux x86-64, stable Rust with the wasm32-unknown-unknown
target, wasm-bindgen-cli 0.2.108, Node with npm, the mujoco 4.1.0 Python
wheel and a Chromium executable. Use a full clone or fetch the pinned
revision first. Set CHROMIUM to the executable path. The helper stages the
historical service and browser modules directly, excluding the old dashboard.
It leaves the worktree and outputs available for inspection.

```sh
out=$(mktemp -d)
git worktree add --detach "$out/source" 3585b342e7276a7480e0dcf1219c524800d17112
python scripts/html/reproduce_123.py "$out/source" "$CHROMIUM" "$out/run"
python scripts/html/audit_transfer.py "$out/run/transfer-results.json" "$out/cartons.csv"
```

The archived CSV must regenerate exactly from its own raw reports.
For a rebuild compare the physical outcomes, ledger and tolerances in the
protocol. Wall time, browser version and build hashes may differ. The
[distribution workflow](../.github/workflows/distribution.yml) also audits
the installed candidate and retains its CSV alongside the historical one.

## Who wrote each part of the #123 run

Each host starts its own world. The native preflight, scored native run and offline browser run share inputs. Each computes its own result.

| State | Writer and boundary |
| --- | --- |
| Inputs | [Fixture generator](https://github.com/Mapped-Assembly/FormaRust/blob/3585b342e7276a7480e0dcf1219c524800d17112/scripts/html/verify_transfer.py#L20-L73) copies the [task](https://github.com/Mapped-Assembly/FormaRust/blob/3585b342e7276a7480e0dcf1219c524800d17112/fixtures/feedback-transfer/task.json#L14-L108), changes geometry, lift authority or stock, and updates the model and configuration hashes. [HTML compiler](https://github.com/Mapped-Assembly/FormaRust/blob/3585b342e7276a7480e0dcf1219c524800d17112/scripts/html/build.py#L22-L76) runs a native preflight and embeds the files and runtime. |
| Commands and clock | [Native CLI](https://github.com/Mapped-Assembly/FormaRust/blob/3585b342e7276a7480e0dcf1219c524800d17112/crates/forma-service/src/physics.rs#L580-L619) and [browser controls](https://github.com/Mapped-Assembly/FormaRust/blob/3585b342e7276a7480e0dcf1219c524800d17112/scripts/html/viewer.html#L122-L144) request 20 ms advances. The [WASM binding](https://github.com/Mapped-Assembly/FormaRust/blob/3585b342e7276a7480e0dcf1219c524800d17112/crates/forma-wasm/src/lib.rs#L375-L415) calls the same [Rust executor](https://github.com/Mapped-Assembly/FormaRust/blob/3585b342e7276a7480e0dcf1219c524800d17112/crates/forma-core/src/execution.rs#L1110-L1155). Rust owns run status, pause, step accumulation and faults. Reset creates a new world. |
| Motion and measurements | [Rust](https://github.com/Mapped-Assembly/FormaRust/blob/3585b342e7276a7480e0dcf1219c524800d17112/crates/forma-core/src/execution.rs#L1357-L1380) interpolates actuator targets. The [native](https://github.com/Mapped-Assembly/FormaRust/blob/3585b342e7276a7480e0dcf1219c524800d17112/crates/forma-service/src/physics.rs#L551-L566) and [browser](https://github.com/Mapped-Assembly/FormaRust/blob/3585b342e7276a7480e0dcf1219c524800d17112/bindings/browser/index.js#L58-L123) adapters set controls, step MuJoCo and read back forces, pose and velocities. MuJoCo evolves the free carton. [Rust](https://github.com/Mapped-Assembly/FormaRust/blob/3585b342e7276a7480e0dcf1219c524800d17112/crates/forma-core/src/execution.rs#L1860-L1876) accepts feedback only after validation and a clock check. |
| Recovery and completion | [Rust clearance policy](https://github.com/Mapped-Assembly/FormaRust/blob/3585b342e7276a7480e0dcf1219c524800d17112/crates/forma-core/src/execution.rs#L1299-L1355) records timeout feedback, adds an eligible lift target and [restarts the dwell clock](https://github.com/Mapped-Assembly/FormaRust/blob/3585b342e7276a7480e0dcf1219c524800d17112/crates/forma-core/src/execution.rs#L1047-L1062) in the same world. The [completion check](https://github.com/Mapped-Assembly/FormaRust/blob/3585b342e7276a7480e0dcf1219c524800d17112/crates/forma-core/src/execution.rs#L1450-L1540) resets dwell on any failed sample and writes a receipt only after sustained success. |
| Reservation and factory time | [Transfer binding](https://github.com/Mapped-Assembly/FormaRust/blob/3585b342e7276a7480e0dcf1219c524800d17112/crates/forma-core/src/factory.rs#L108-L198) ties the physical job to the task and package digest. Each snapshot rebuilds the schedule. Only a completed run with a completed last receipt at the measured time gives the job a finish tick. Terminal snapshots drain eligible virtual work without taking more physics steps. A fault leaves the carton locked at its last confirmed station. |
| Stock and history | [Scheduler](https://github.com/Mapped-Assembly/FormaRust/blob/3585b342e7276a7480e0dcf1219c524800d17112/crates/forma-core/src/factory.rs#L279-L364) previews on a ledger copy, reserves capacity and entity keys, then applies due events. [Ledger](https://github.com/Mapped-Assembly/FormaRust/blob/3585b342e7276a7480e0dcf1219c524800d17112/crates/forma-core/src/lifecycle.rs#L378-L528) checks identity, revision, time and location, transforms the separate blank into a spare, moves the verified carton to the dock and retires dispatched stock. Dispatch to `truck-3` is virtual throughout. |
| Presentation and audit | [Viewer](https://github.com/Mapped-Assembly/FormaRust/blob/3585b342e7276a7480e0dcf1219c524800d17112/scripts/html/viewer.html#L80-L120) renders the live frame and copies the snapshot into `window.report`. [Verifier](https://github.com/Mapped-Assembly/FormaRust/blob/3585b342e7276a7480e0dcf1219c524800d17112/scripts/html/verify_transfer.py#L126-L180) drives controls, compares hosts and writes reports. Neither the canvas nor the audit awards a transfer. |

## When the criteria entered the repository

- **Before #123.** [#122 documentation](https://github.com/Mapped-Assembly/FormaRust/blob/46f857fab4f41d3aa77d893adba1fe67a9aa0ea3/docs/portable-factory.md#L79-L97) specifies 1 ms factory ticks, measured movement and settling, retained reservations and virtual dispatch. The numerical gates were already in the [machine package](https://github.com/Mapped-Assembly/FormaRust/blob/46f857fab4f41d3aa77d893adba1fe67a9aa0ea3/fixtures/feedback-transfer/machine-package.json#L35-L92) and [task](https://github.com/Mapped-Assembly/FormaRust/blob/46f857fab4f41d3aa77d893adba1fe67a9aa0ea3/fixtures/feedback-transfer/task.json#L6-L15). The slide targets 100 mm at 65 mm/s with 0.25 mm tolerance. Carton X, Y and Z must stay in [120, 126], [−3, 3] and [13, 17] mm, with displacement ≥90 mm, linear speed ≤0.005 m/s and angular speed ≤0.1 rad/s. Dwell is 180 ms with a 3.5 s timeout per attempt. The [model](https://github.com/Mapped-Assembly/FormaRust/blob/46f857fab4f41d3aa77d893adba1fe67a9aa0ea3/fixtures/feedback-transfer/model.xml#L1-L15) fixes a 2 ms step, 80 g carton and ±8 N drive limit. [#122 verifier](https://github.com/Mapped-Assembly/FormaRust/blob/46f857fab4f41d3aa77d893adba1fe67a9aa0ea3/scripts/html/verify_transfer.py#L42-L70) allowed a reported dwell ≥0.1799 s and [compared](https://github.com/Mapped-Assembly/FormaRust/blob/46f857fab4f41d3aa77d893adba1fe67a9aa0ea3/scripts/html/verify_transfer.py#L107-L119) exact factory state and terminal XYZ within strictly less than 0.2 mm per axis.
- **Added with #123.** [Recovery rules](https://github.com/Mapped-Assembly/FormaRust/blob/3585b342e7276a7480e0dcf1219c524800d17112/docs/portable-factory.md#L107-L139) require an unfinished axis after the commanded trajectory and positive obstacle contact. One retry keeps drive force applied. The [fixture](https://github.com/Mapped-Assembly/FormaRust/blob/3585b342e7276a7480e0dcf1219c524800d17112/scripts/html/verify_transfer.py#L29-L47) offers lift targets of 75 and 50 mm at 80 mm/s. The shorter 50 mm command takes 0.625 s. The jam reduces lift authority from ±16 N to ±0.001 N. [Verifier windows](https://github.com/Mapped-Assembly/FormaRust/blob/3585b342e7276a7480e0dcf1219c524800d17112/scripts/html/verify_transfer.py#L85-L104) require obstruction X strictly between 64 and 66 mm at a timeout strictly between 3.49 and 3.51 s and final time below 7.01 s. These are test tolerances. They do not extend the controller budget. Repository history establishes which criteria predate the merge, without establishing when the first private trial ran.
- **Later #127 controls.** The [paired fixture](https://github.com/Mapped-Assembly/FormaRust/blob/772bcff1c9a561b5530d84842db0b647b0ad82dc/scripts/html/verify_workcell.py#L51-L110) caps forward thrust at 1.5 N, changes drive `kv` from 60 to 12 and requires ≥0.70 N bed support and zero pusher force throughout dwell. Its [audit](https://github.com/Mapped-Assembly/FormaRust/blob/772bcff1c9a561b5530d84842db0b647b0ad82dc/scripts/html/verify_physical.py#L71-L91) also checks contact completeness and separation at receipt and final feedback. A #123 pass establishes displacement and settling only. A terminal sample cannot establish release or support throughout dwell.
