# FormaRust

FormaRust is the Rust implementation of Forma for CAD authoring, assembly and simulation. The standalone workspace runs without a legacy CAD installation. [What changed in 0.3.0](docs/release-0.3.0.md) · [Installation and migration](docs/workspace-launcher.md)

[Build the standalone Forma Studio HTML](docs/studio.md#standalone-browser-edition). Open it offline, select a local GGUF model and describe a machine. Rust/WASM generates the CAD and runs the simulation with MuJoCo inside the browser. The [service-backed edition](docs/studio.md#service-backed-edition-on-linux-or-wsl2) remains available.

Browser execution and editing now share the Rust core through [WASM bindings](docs/browser-runtime.md). The supported position-servo task path runs MuJoCo locally without the OF HTTP runtime. The guided CLI also supports mechanical part authoring and STEP export.

[Resume a running simulation offline](scripts/html/README.md#resume-a-native-dwell-offline-166) from a standalone HTML file. The indexing-cell example restores a paused native MuJoCo dwell in Rust/WASM, including its completed receipts.

[Carry a guided job through offline HTML and back to Rust](scripts/html/README.md#portable-jobs-167). Correct one failed answer, advance the simulation and save a new standalone copy before reattaching a local model.

[Generate a MuJoCo simulation from guided CAD](scripts/html/README.md#generate-physics-from-guided-cad). Run a rigid assembly on a rotary inspection fixture, inspect its mass and inertia, and bring the offline checkpoint back to Rust.

See the [mobile navigation preview](docs/navigation.md) for read-only pathfinding from MuJoCo geometry.

See the [portability matrix and replay commands](docs/portability.md).

[World ownership and handoff](docs/world-ownership.md) · [Historical scene migration](docs/scene-authority.md)

[Trace physical inventory](docs/entity-lifecycle.md) from opening stock through processing, packing and dispatch with `forma-service audit-lifecycle`.

## Run

[Turn a project brief into mechanical components and dependencies with a local model](docs/guided.md). Use `forma-service guided` to propose missing dimensions and materials, review assumptions and retry only the failed task. [Export rectangular STEP solids](docs/guided.md#generate-step-solids-from-accepted-specifications) with `forma-service guided cad FILE OUTPUT_DIR`. Repeat the command to resume or repair individual parts.

[Solve a branching assembly](docs/guided.md#solve-branching-assemblies-with-face-constraints) with local-model feature proposals, rectangular pockets and through-cuts, and Rust face constraints. [Inspect the four-solid housing](evidence/guided-constraints/assembly.step).

[Generate a display frame](docs/guided.md#assemble-plates-with-aligned-through-windows) with matching through-windows, automatic plate positioning and per-component retries. [Inspect the resulting STEP assembly](evidence/guided-frame/assembly.step).

[Run the embodied agent end to end](fixtures/e2e/README.md) across three native MuJoCo machines, then audit its actions and shared memory offline.

Install a stable Rust toolchain with Cargo, rustfmt and Clippy, then:

```bash
cargo test --workspace --locked
cargo run --locked -p forma-service -- import-oi room-table < fixtures/room-table.oi.json > /tmp/forma-scene.json
cargo run --locked -p forma-service -- validate < /tmp/forma-scene.json
cargo run --locked -p forma-core --example edit_scene > /tmp/edited-scene.json
```

The import/validate CLI reads JSON on stdin, writes a validated snapshot on stdout,
and exits nonzero with an error on stderr for invalid/unsupported inputs.

## Start the shared local service

```bash
cargo run --locked -p forma-service -- serve --port 0 --allow-origin http://localhost:5173
```

The service prints a readiness JSON line containing its selected loopback endpoint.
Use that endpoint in another terminal:

```bash
python -m pip install ./python
python -m forma_client --endpoint http://127.0.0.1:PORT --fixture fixtures/room-table.oi.json
```

Replace `PORT` with the reported port. The example loads the fixture, moves the
table and reads the new revision through a second client. Add `--data-dir ./scene-data` to enable explicit durable saves before stopping. See [HTTP protocol](docs/http.md).

The editing example moves the table, creates/resizes a parent-relative work zone,
then undoes and redoes the resize. Receipts go to stderr and the final revision-5
snapshot goes to stdout. See [edit commands](docs/editing.md) for retry/history rules.

## Boundaries

- `forma-core`: serializable identities, asset references, instances, rectangular
  planning regions, stable selection targets, validation, source adaptation.
- `forma-service`: CLI and loopback HTTP interface using the public core API.
- `python`: installable typed client using the same JSON protocol as future OI consumers.
- `fixtures`: an actual OI-produced portable room/table scene and coordinate goldens.
- [Contract mapping](docs/contracts.md): units, versions, ownership and unsupported data.
- [Fixture provenance](fixtures/README.md): source revisions and reproduction.

The Rust snapshot owns current placement and region data. Its source archive is
provenance, not a second editable scene. Geometry stays in OpenForma;
rendering/picking stays in OI. No physical changes are inferred from planning regions.

Roadmap: [MVP epic #1](https://github.com/Mapped-Assembly/FormaRust/issues/1).


## Durable installed demo

See [the installed demo quickstart](docs/installed-demo.md) for the packaged UI/service/Python workflow, explicit saves and restart recovery. Build and test a downloadable artifact using the manual **Installed Linux demo** workflow; it pins the OI consumer commit and runs the actual browser against an offline-installed bundle. No release is published automatically.

## Asset authoring jobs

The [versioned asset-job API](docs/asset-jobs.md) accepts generation and pinned-version edit requests through the same interface for manual tools and agents. It supports idempotent retries, cancellation and durable lifecycle recovery. Enable the [installed OpenForma adapter](docs/openforma-adapter.md) to execute declarative generation and pinned-version edits. Without that explicit configuration, requests remain queued. Job completion and scene application are separate phases; publication into scenes is #11.

## Environmental evaluation (EcoIR)

[EcoIR v1](docs/ecoir.md) brings the existing Faux Cap water-budget and conservative
tracer models into `forma-core`. Evaluate strict declarative documents through the
native CLI or Python/HTTP client, using the same Rust solver and pinned scene IDs.
Original trajectories are regression fixtures. These are batch environmental
studies; live equipment coupling and calibrated environmental predictions are not
implied.
