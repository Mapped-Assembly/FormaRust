# Run a workcell with or without a viewer

The [catalog](demo-catalog.md) distinguishes physical actions from recorded, virtual and scripted steps. Two examples now run through the same installed Rust command. The yard moves one guided carton. The rotary cell moves one of two hinges. Only project data changes between them.

## Run from the extracted workspace

From the directory containing `forma-demo`, use a new output directory for each invocation. No running service, browser, model, Python interpreter or legacy application is needed for the native run.

```sh
BUNDLE="$PWD/forma-demo"
"$BUNDLE/bin/forma-service" live project "$BUNDLE/fixtures/projects126/yard" yard-result
"$BUNDLE/bin/forma-service" live project "$BUNDLE/fixtures/projects126/rotary" rotary-result --html "$BUNDLE/runtime/live-kit"
```

The first command runs headlessly. The second runs headlessly and also writes `rotary-result/world.html`. Add the same `--html` option to the yard command to inspect a transfer. Open the HTML offline and choose **Resume**. For a transfer, choose **Confirm transfer** after motion stops. Save the result and compare it with `final.forma.zip`. **Run agent** selects a different control policy and may stop early. Replay cannot advance a checkpoint.

A valid physical failure exits normally. Read `accepted` in `result.json` before counting success. A rejected input exits with an error before publishing results.

| Output | Meaning |
| --- | --- |
| `start.forma.zip` | Tick zero, selected instance, accepted goal, pinned model and initial reservations. The browser receives these bytes. |
| `final.forma.zip` | Native solver state, action history and inventory after the decision. A compatible host can inspect the archive using `forma-service live inspect`. |
| `result.json` | Project and checkpoint hashes, target, measurements, terminal tick, motion status, acceptance and any inventory rejection. |
| `world.html` | Optional #118 offline export of the start checkpoint. Each live run makes its own measurements. |

## Project contract

Place `project.json` beside a standard [live workcell](live-checkpoints.md). The [yard](../fixtures/projects126/yard/project.json) and [rotary](../fixtures/projects126/rotary/project.json) directories contain the complete inputs. The following declaration targets the shipped yard.

```json
{
  "schema_id": "forma.workcell-project/1",
  "configuration_sha256": "dbf2508cfc161de2ab8f7e49a1b2760f63d613644a0b32e654fddce420fd7284",
  "instance": "west",
  "position": 150,
  "unit": "mm",
  "requires": [
    "physics.interactive",
    "inventory"
  ],
  "acceptance": "confirmed_transfer"
}
```

| Existing contract | How the project uses it |
| --- | --- |
| [Scene and machine selection](../crates/forma-core/src/execution/instance.rs) | `observation.json` sets the world, run, scene revision, instance, pose, axes, frame and scope. `instance` must match the selection. A project cannot authorize a different copy. |
| [Machine and solver bindings](../crates/forma-core/src/physics.rs) | `configuration.json` pins the MJCF and maps axes to real actuators. Its SHA-256 must agree with the project, observation and machine package. Preserve the canonical compact JSON when changing pins. |
| [Process and action](../crates/forma-core/src/execution.rs) | One absolute position uses the authorized action in `machine-package.json`. A scalar must be in range and in the declared `mm` or `degree` unit. Completion requires simulated feedback, a positive position tolerance and dwell, plus a bounded timeout. |
| [Host discovery #112](../crates/forma-core/src/capabilities.rs) | `requires` must contain exactly `physics.interactive`, plus `inventory` for a transfer and `factory` for a shift calendar. The compiler negotiates each requirement. The offline host restores the compiled goal through the pinned WASM and MuJoCo adapters. |
| [Scheduling #115](../crates/forma-core/src/factory/schedule.rs) | Optional `shifts` maps the selected instance to sorted, nonoverlapping half-open windows in solver ticks. Omission means continuous availability. Starting at tick zero, the operation must fit through its timeout plus one boundary tick without an off-shift gap. Adjacent shifts can share a boundary. This check grants no production credit. |
| [Inventory #114](../crates/forma-core/src/execution/transfer.rs) | A configured transfer requires `confirmed_transfer`. The Rust ledger reserves its lot and checks revision, owner, tick and operation on reconciliation. A confirmed return to source earns zero dispatches. A jam retains the reservation. |
| [Portable evidence #118](../crates/forma-core/src/execution/live.rs) | The authoritative clock counts integrated steps, excluding command revisions. The same live cursor carries measured state, receipts and reservations across hosts. |

`settled_motion` qualifies only a position move without a transfer. For `confirmed_transfer`, completing the drive is insufficient. The solver must observe driver contact, release, sufficient support and a stable destination for at least ten samples. Native reconciliation and the browser’s **Confirm transfer** control use the same `html-confirm` operation ID for idempotent inventory comparison.

This first profile handles a single selected, single-axis goal. It excludes controller programs, multi-job schedules and full production lines. P2 will migrate the ten-carton line and a distinct yard layout. Staging in the existing eight-handoff example remains scripted.

## Reproduce renderer independence

With the [native engine and browser kit](../scripts/html/README.md) installed, run from the checkout on Linux. Use the matching version of the executable and live kit. The verifier needs Playwright with Chromium. Set `CHROME_PATH` only to select an existing Chromium executable.

```sh
export LD_LIBRARY_PATH="$BUNDLE/lib"
python scripts/portability/verify_projects.py "$BUNDLE/bin/forma-service" "$BUNDLE/runtime/live-kit" target/projects
```

Each adverse trial moves only a physical stop, updates the content pins and retains the original command. The reference run has only the native binary, MuJoCo and data on its path. Adding the export kit must leave both native saves and the report unchanged.

Two isolated offline clients then start from the exact same checkpoint. The bare client receives only the worker, solver binaries, checkpoint and transfer identity. It cannot request a graphics context. The second opens the exported viewer, orbits while paused and must draw real WebGL geometry before and during the run. The test compares the WASM binaries, worker commands and initial and terminal feedback across the two clients. It checks terminal native observations and requires all three final archives to match byte for byte. Native reopens both browser saves. No client receives the native verdict as input.

The [execution workflow](../.github/workflows/execution.yml) publishes the projects, HTML, checkpoints and measurements in `renderer-independence`. The [distribution workflow](../.github/workflows/release-wheel.yml) checks both platform packages and reruns the three hosts against installed Linux inputs under `offline-html-linux-x86_64/projects`. Read `summary.md` for outcomes and `report.json` for hashes and rejection cases. Draw counts vary with the display. They never count toward success.
