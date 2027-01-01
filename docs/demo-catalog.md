# What each FormaRust demonstration proves

[Open the migration ledger](demo-catalog.csv) for [#126](https://github.com/Mapped-Assembly/FormaRust/issues/126). Each row identifies a project or a group of variants that share an execution path. The ledger names the input files, reproduction command, state writers, model coverage, unsupported steps, custom adapters and migration phase. Filter by `migration` to find the next candidates. The inventory includes design tools and archives so their output cannot be confused with live production evidence.

## Where to begin

| Project | Current evidence | Migration |
| --- | --- | --- |
| `installed-yard`, `installed-rotary` | Two data-only inputs for the [same installed command](workcell-projects.md). Compare fresh solver runs with and without Three.js. | P1 defines the shared path. |
| `installed-transfer-line` | Ten free cartons in one continuous MuJoCo run. Each carton must settle on its own bed after the pusher releases it. Dispatch ends at the dock. | P2 checks a clear run, a successful lift, a jammed lift and a missed push. |
| `installed-shipping-yard` | Four pallets arrive at the receiving dock. Four others must stay supported on a truck as it travels seven metres. All eight start in the same world. | P2 checks the full visit, a blocked first receipt and an interrupted departure. |
| `installed-locator` | A fixed gantry program places and releases the stops in MuJoCo. A spring pulls a preloaded spacer against the fixture. | P3 checks alignment under load with both stops seated and with the right socket empty. |
| `installed-moisture` | EcoIR compares daily water storage in uncovered and covered beds over seven days. The weather, material parameters and 20 L gain threshold are illustrative. | P3 checks conservation and the gain or loss in each of five synthetic scenarios. |
| `installed-mill` | MuJoCo measures feed, wrap and transport for one roll. The lifecycle ledger tracks cloth yield, trim, wasted film and package ancestry. | P3 checks a clear run, a successful and a failed gate lift, an unrelated stop, a narrow cut, missed wrap and closure contacts, and pallet slip. |
| `installed-brackets` | A shared jig guides a rotating spindle through two breakaway cores. Each keyed fastener must lift its own blank after the key retracts. | P3 checks weak press and quill drives, stalled rotation, a missing lock and reopening under load. |
| `installed-gantry-brackets`, `installed-gantry-freight`, `installed-gantry-shelter` | The order planner assigns lots to a common XYZ gantry. The solver measures grip, lift, release and support. These are handling trials. | P3 checks 18 transfers, a missed grip, a slipping load, a low stack and reopening in transit. |
| `installed-microquad` | MuJoCo runs one 18-piece kit from a bare board through insertion, release, lift and return. | P3 checks seating, latch retention and load transfer after the tools withdraw. |
| `installed-lab` | MuJoCo measures bottle transfers and piston travel for three synthetic blue dye samples. | P3 checks independent calibration, control and sample readings, retries, retained liquid and waste. |
| `installed-warehouse` | Three pallets each carry eight housings. Two receiving slots feed one guided fork and one dispatch bay. | P3 checks delivery order, pickup, support through transport, release, gate recovery and continued custody on failure. |
| `installed-contention` | Two machines compete for a shared clamp and a 1,000 mg steel blank. MuJoCo moves three pre-segmented portions to outlets. | P3 checks both winners, clamp contact, jam recovery and conservation across the two splits. |

## Historical comparisons

The [production projects](workcell-projects.md#manufacturing-and-gantry-orders) preserve the order data from `bracket-plan` and `gantry-orders`. The original planner remains available for projections. The Python sandbox retains its randomized and model-policy benchmarks. The four installed projects require neither Python nor a model service to run.

`textile-mill` schedules virtual jobs and `mill-packaging` audits a supplied history. The Studio variant `mill-xy` measures two axis moves. The [installed mill](workcell-projects.md) uses a reduced rigid-body model with material balances. Fibre formation and film deformation remain outside its scope.

The [#123 mixed transfer](physical-baseline.md) remains a regression. Its six paired trials include 27 virtual bypasses and 29 virtual dispatches. `mixed-transfer-123` runs the experiment and `transfer-123-archive` audits the saved records. In `transfer-line-124`, the ten transfers have physical evidence and the subsequent truck dispatch is virtual.

The retired `shipping-yard-visit` staged eight independent handoffs. Each used its own clock and journal. The installed yard keeps the same loads, truck and reservations through unloading, reloading and departure. A blocked departure preserves the four inbound receipts and all four outbound reservations.

The [#124 reference recording](installed-evidence.md) remains available as `installed-comparison`. It replays prior measurements. For fresh results, run `installed-locator` or `installed-moisture`. Keep the earlier assembly, proof and moisture reference checks for comparison.

The retired `microquad-assembly` page (`Microquad-MuJoCo.html`) scripted a SCARA production line with staged kits. [#124](https://github.com/Mapped-Assembly/FormaRust/issues/124) tested the locator instead. The [installed microquad](workcell-projects.md) uses the kit in a single guided mechanical cell. The proof lift tests how the assembly carries a load. It does not establish electrical function, powered flight or production throughput.

The retired `lab-process` page (`Forma-Lab-Floor.html`) used a Rust scheduler and separate ledgers for three synthetic blue dye samples. It timed the courier motion and checked fork alignment geometrically. The [lab workbench](../fixtures/README.md) remains a separate furniture design example.

The [warehouse schedule](../fixtures/factory/warehouse.json) checks dependencies and capacity with virtual handoffs. The [warehouse](../scripts/portability/warehouse.mjs) and [contention](../scripts/portability/contention.mjs) transaction tests cover conflicts, restart and persistence. These remain separate ledger regressions. For physical evidence, use `installed-warehouse` and `installed-contention`. The warehouse ends at the outbound bay. The stock model separates existing sections and makes no claim about fracture.

The historical DS–01 yard has a [description](https://github.com/Mapped-Assembly/FormaRust/issues/118) but still lacks a reproducible project. For missing and retired projects, `sources` points to the context for the gap and `command` is `unavailable`. Recover the project and pin its inputs before treating it as runnable.

## Reading a row

- `physics` identifies measured motion or contact within the stated scope. `mixed` combines measured, staged, timed or policy-driven steps. Only a measured step can support a physical claim.
- `ledger` covers scheduling, declared transformations or projected inventory. `study` covers numerical models and geometric checks. `design` covers authoring and exchange.
- `replay` reads prior results. It cannot authorize new dispatches. `retired` marks a removed implementation. `missing` records the lack of a pinned source.

Commands are individual reproduction steps from the repository root on Linux. Use a fresh output directory per trial. Some rows build a page, check a saved run or preflight a suite. Their scope is recorded in `coverage` and `unsupported`. Only the installed projects use the new command. Remaining paths record migration work.

| Family | Setup and generated inputs |
| --- | --- |
| Installed projects and HTML | Set `BUNDLE` to the extracted workspace root, `VALIDATOR` to `target/debug/examples/html_manifest` and `CHROMIUM` to the Chromium executable. See the [HTML build guide](../scripts/html/README.md), [execution workflow](../.github/workflows/execution.yml) and [installed distribution workflow](../.github/workflows/distribution.yml) for matching kits, binaries and prior steps. |
| Studio, CAD and labs | See [Studio](studio.md), [Workbench](workbench.md), [guided projects](guided.md), [Booleans](spatial-booleans.md), [surface cases](surface-acceptance.md) and [finish inputs](surface-recipes.md). |
| Manufacturing and agents | Use the [native engine setup](physical-sandboxes.md). The [locator workflow](../.github/workflows/locator-tooling.yml) prepares proof and bridge inputs. The [agent workflow](../.github/workflows/goose-spike.yml) prepares arm fixtures. The [playback guide](embodied-p7-playback.md) covers archived dependencies. |

## Checking coverage

Stage new inputs before running the inventory check. It reads the Git index so the same audit works when CI omits large evidence files from its checkout.

```sh
python scripts/catalog/verify.py
python -m unittest discover -s scripts/catalog
```

The check validates row structure, source paths, command references and explicit historical classifications. It discovers HTML pages, Rust examples, HTML verification scripts, factory definitions, workcell packages and study manifests. A new marker needs an entry in `sources`. Review bespoke generators without these markers manually. Add a discovery rule for a new project format.

The checker requires each installed row to name its own inputs, evidence type and shared command. It never executes CSV commands. The [execution workflow](../.github/workflows/execution.yml) compares native, renderer-free WASM and Three.js outcomes for every installed project. Its `renderer-independence` artifact includes the inputs, results and returned saves. See [workcell projects](workcell-projects.md) for the reproduction steps. Catalog-wide runtime enforcement remains work under P5.
