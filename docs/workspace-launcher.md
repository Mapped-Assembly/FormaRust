# Persistent workspace launcher — milestone 1

The general launcher starts an empty workspace or reopens its saved scene. It
never generates the demo arm, starts a machine runtime, claims a lease or arms
hardware. Rust handles declarative CAD jobs by default.

After extracting the reviewed workspace archive:

```sh
python3.12 forma-demo/run-forma.py start --workspace ./my-project
```

The first invocation installs from the bundled wheels without network downloads.
The dashboard opens and connects automatically. Its normal scene and asset editing
controls remain available. From the installed environment, the public commands are:

```sh
forma-demo/.forma-venv/bin/forma start --workspace ./my-project
forma-demo/.forma-venv/bin/forma status --workspace ./my-project
```

The standalone client wheel provides `forma`. Select a reviewed extracted bundle
with `--bundle PATH` or `FORMA_BUNDLE`, or use `forma install --workspace PATH
--manifest URL` with the matching platform manifest. On Windows x64 use
`py -3.12 forma-demo/run-forma.py start --workspace .\my-project`.
Each platform needs its own archive. No registry access is required after install.

## Authoring and migration

Only Rust authoring is available. Unset `FORMA_WORKSPACE_AUTHORING` or use
`rust`. Stop the previous service and back up the complete project including
`.forma`, saved scenes and `forma-workspace`. Test on a copy with a new bundle
and an explicit `--bundle` path. Keep the old archive and component pin intact.
Existing v1 manifests are checked against their original hashes. Historical
Python source is data and is never executed. Reopen saved scenes with their
original versions and inspect STEP and preview artifacts before editing.

Native generation creates immutable v2 assets. For unsupported edits or an
incompatible base, keep the prior pin, preserve the original STEP and rebuild
a supported declaration as a separate asset. See the [operation inventory](https://github.com/Mapped-Assembly/FormaRust/blob/dev/fixtures/cad175/operations.json).
Do not replace an exact surface with a preview. For release rollback stop the
new service and reopen the untouched backup with its matching archived bundle.
Keep newer revisions separately. Never downgrade a live store in place.

## Workspace contents and ownership

- `.forma/workspace.json`: versioned scene selection and expected Rust workspace identity.
- `.forma/scenes/`: Rust-owned durable scene/job storage; never edit it by hand.
- `.forma/services.json`: current service addresses, exact identity, readiness and log location. No credentials or authoritative scene state.
- `.forma/logs/<launch-id>/`: logs for each invocation.
- `forma-workspace/assets/<asset-id>/vN/`: immutable native asset versions.

The first launch chooses an available dashboard port and subsequent launches reuse
that workspace URL from `.forma/services.json`. `--ui-port` can explicitly change it;
an occupied dashboard port fails without silently changing the address. The Rust
API can use an ephemeral port on each launch; `--port` chooses an explicit port.
`--no-browser` prints the dashboard URL for headless/WSL usage.

The dashboard reads `/.well-known/forma-workspace` from its own origin to discover
the current endpoint, scene and workspace identity. This response is not cached and
contains no credentials. Opening the bare workspace URL automatically connects;
endpoint query parameters, a Connect step and browser-stored addresses are not
required. Connection only reads workspace state; starting agent inference remains
an explicit action.

A second start with the same backend reports the existing verified endpoint and
exits. It never creates another scene authority or stops the first launcher.
An unavailable/starting workspace reports an error instead of reusing an unchecked
URL. Independent workspace directories may run simultaneously.

## Persistence and restart

Use **Save scene** to establish an explicit durable checkpoint. Ctrl-C also attempts
to save the current scene revision before shutting down its owned services. If
concurrent writes prevent that checkpoint, shutdown reports an error; previously
saved work remains intact. Abrupt termination does not promise to preserve unsaved
layout edits. Asset publication follows the existing durable Rust contract.

Restart reopens the exact saved scene, assets and dependencies under the same
workspace identity and a new service session. Missing/corrupt saved state is an
error, never a reason to reset the workspace. Persisted runtime guards remain
present: this milestone does not attach or reconcile machines after restart.
Unknown/new runtime epochs still require explicit reconciliation before motion.

## Verification

The installed acceptance test uses an extracted archive outside source checkouts:
empty automatic connection; native generation/publication via the same service;
UI edit/save; repeated startup; graceful restart with exact snapshot comparison;
preserved runtime guards without a running machine; occupied ports; corrupt saved
state; and shutdown cleanup. No agent/MCP host configuration is installed yet.

Build with `scripts/package_demo.py --workspace` and an exact reviewed UI revision.

## Optional embodied agent

Bundles built with `--embodied-agent` include the SO-101 example, Goose
runner and independent evaluator. Read [the agent guide](agent/README.md)
in the distribution. Set the provider credentials and allowed model list on
the host before startup. Opening the workspace never starts inference.

## Dashboard STEP import

The packaged dashboard passes STEP files to the FormaRust Workbench WASM reader
in an isolated worker. Supported solids are displayed as placed parts in millimeters
under a flat assembly root. The dashboard preview does not preserve nested product
metadata or presentation colors. Keep the original file for exchange. Unsupported
profiles and wire-only inputs fail explicitly. The build removes the dashboard's
previous importer before npm installation. The archive check independently rejects
its JavaScript and WASM payloads.

## Simulate a published solid

Save the reopened scene snapshot (the JSON returned by the client's
`snapshot` method) as `room.json`. For an instance named `plate`, run
this from the directory containing the extracted package and project.

```sh
forma-demo/bin/forma-service asset-slide ./my-project/forma-workspace plate < room.json
```

On Windows use `forma-service.exe` with the same arguments in cmd.exe.
The command resolves the instance's pinned version, checks the published
digests and replays the feature tree to reproduce the STEP export. It loads
the verified STL at millimeter scale into MuJoCo and sets mass from the
analytic solid volume and aluminum density (2700 kg/m³). The fixture accepts
one native aluminum solid and measures translation along a spring without
contacts or rotation. It does not evaluate assembly collisions or import
arbitrary STEP files.

The clean Linux and Windows jobs run
`python scripts/installed-distribution-test.py <workspace-archive.tar.gz>`
with Python 3.12. Each writes a sibling `*.asset-slide.json` report with
archive and binary hashes, version pins, STEP hashes and motion samples.
The #184 plate test compares both pocket depths against the analytic spring
solution, rejects a substituted STEP and repeats the original run after rollback.

With `--html-output dist/html`, the [standalone acceptance workflow](../.github/workflows/release-wheel.yml) verifies both runtime kits and the installed project files. Windows runs and exports the default locator, moisture, mill, microquad, lab, production, warehouse and contention projects. Linux also checks mill jams, assembly failures, lab faults, blocked transfers and competing claims. It compares native saves with both offline browser hosts.

## Run a project directly

The installed service can run a workcell or a moisture study without starting the dashboard. Run these examples from the directory containing the extracted bundle. Use a fresh output directory for each trial.

```sh
forma-demo/bin/forma-service live project forma-demo/fixtures/projects126/yard yard-result
forma-demo/bin/forma-service live project forma-demo/fixtures/projects126/rotary rotary-result --html forma-demo/runtime/live-kit
forma-demo/bin/forma-service live project forma-demo/fixtures/projects126/transfer-line line-result --html forma-demo/runtime/live-kit
forma-demo/bin/forma-service live project forma-demo/fixtures/projects126/shipping-yard shipping-result --html forma-demo/runtime/live-kit
forma-demo/bin/forma-service live project forma-demo/fixtures/projects126/locator locator-result --html forma-demo/runtime/live-kit
forma-demo/bin/forma-service live project forma-demo/fixtures/projects126/moisture moisture-result --html forma-demo/runtime/live-kit
forma-demo/bin/forma-service live project forma-demo/fixtures/projects126/mill mill-result --html forma-demo/runtime/live-kit
forma-demo/bin/forma-service live project forma-demo/fixtures/projects126/brackets brackets-result --html forma-demo/runtime/live-kit
forma-demo/bin/forma-service live project forma-demo/fixtures/projects126/gantry-brackets gantry-brackets-result --html forma-demo/runtime/live-kit
forma-demo/bin/forma-service live project forma-demo/fixtures/projects126/gantry-freight gantry-freight-result --html forma-demo/runtime/live-kit
forma-demo/bin/forma-service live project forma-demo/fixtures/projects126/gantry-shelter gantry-shelter-result --html forma-demo/runtime/live-kit
forma-demo/bin/forma-service live project forma-demo/fixtures/projects126/microquad microquad-result --html forma-demo/runtime/live-kit
forma-demo/bin/forma-service live project forma-demo/fixtures/projects126/lab lab-result --html forma-demo/runtime/live-kit
forma-demo/bin/forma-service live project forma-demo/fixtures/projects126/warehouse warehouse-result --html forma-demo/runtime/live-kit
forma-demo/bin/forma-service live project forma-demo/fixtures/projects126/contention contention-result --html forma-demo/runtime/live-kit
```

Inspect `result.json` for the outcome. Omit `--html` and its kit path to run headlessly. To compare an offline run, open the output directory's `world.html`, choose **Resume**, then save the result and compare it with `final.forma.zip`. Only the single-carton `yard` example needs **Confirm transfer** after motion stops.

The [batch projects](workcell-projects.md) advance automatically from measured contacts and release. In `transfer-line`, ten cartons move to the dock. In `shipping-yard`, four inbound pallets unload and four outbound pallets leave on a truck. Check `inventory.batch.trace` in `result.json` for the measurements at each action boundary. A jam can leave reservations outstanding even when other loads succeeded.

In `mill`, inspect `inventory.process.trace` for measurements and any retry, then check `inventory.process.ledger` for cloth yield, trim and scrap in milligrams, film use and waste in millimetres, and the shipment decision. The pallet’s `input_ids` contains only the directly loaded carton. Its `lineage` includes the pallet, the carton, the roll and their contributing materials. Before loading, the pallet has no inputs and its lineage contains only itself. Dispatch preserves both lists. The model follows one roll through a rigid-body mill and packaging line. Material balances use measured travel and contact. They do not simulate fibre formation or film deformation.

In `brackets`, check `inventory.production.trace` for bushing contact, spindle rotation during penetration, core collection and the lift of each blank by its fastener. The [gantry orders](workcell-projects.md#manufacturing-and-gantry-orders) use the same controller and contact measurements for handling. Check `inventory.production.receipts` for the input lots, tools and output membership of each completed batch.

In `microquad`, inspect `inventory.assembly.trace` for each insertion, release and proof step. Check `measurements` for lift and load, then `input_ids` for the 18 inputs in kit order. The completed product’s `lineage` contains those inputs and the finished microquad. A blocked assembly retains its reservations and reports both lists empty. The test covers mechanical retention in a guided cell. It does not simulate electronics or flight.

In `lab`, follow each bottle from intake to its bench in `inventory.assay.trace`. Piston strokes determine the mass dispensed. In `inventory.assay.benches`, check the calibration, control and triplicate measurements against the stock, cell and waste balances. A failed control or short fill can consume stock even if the bench later recovers. The model uses synthetic optical readings and assumes ideal mixing.

For `warehouse` and `contention`, inspect `inventory.routing.trace` for measured motion and contact. Match each handoff to its entry in `inventory.routing.stock`. The warehouse delivers three lots of eight housings through a shared fork. The contention project separates 1,000 mg of pre-segmented steel into 600, 250 and 150 mg portions. A failed transfer keeps its reservation. A blocked clearance attempt cannot earn a dispatch or consume the held material.

In `locator`, MuJoCo runs a fixed gantry program and measures whether the assembled fixture holds a spacer in alignment under load. In `moisture`, EcoIR computes seven daily water balances for each pair of uncovered and covered beds. Check each scenario separately against the 20 L gain threshold. The weather and cover properties are synthetic. Both projects support live continuation only. The [#124 recording](installed-evidence.md) remains available for reviewing earlier measurements.
