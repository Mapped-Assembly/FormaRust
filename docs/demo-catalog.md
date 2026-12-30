# What each FormaRust demonstration proves

[Open the migration ledger](demo-catalog.csv) for [#126](https://github.com/Mapped-Assembly/FormaRust/issues/126). Each row identifies a project or a group of variants that share an execution path. The ledger names the input files, reproduction command, state writers, model coverage, unsupported steps, custom adapters and migration phase. Filter by `migration` to find the next candidates. The inventory includes design tools and archives so their output cannot be confused with live production evidence.

## Where to begin

| Project | Current evidence | Migration |
| --- | --- | --- |
| `installed-yard`, `installed-rotary` | Two data-only inputs for the [same installed command](workcell-projects.md). Compare fresh solver runs with and without Three.js. | P1 defines the shared path. |
| `transfer-line-124` | Ten independently observed cartons. Final dispatch in this fixture is virtual. | P2 moves the full line onto the common path. Keep the [original mixed trial](physical-baseline.md) as a separate regression. |
| `shipping-yard-visit` | Eight guided solves with scripted staging. Each handoff has its own journal. | P2 needs a distinct yard layout. The one-carton example cannot qualify the entire visit. |
| Textile mill and packaging | The virtual mill schedules work. Its ledger tracks packaging and trim. The Studio variant observes two XY moves. | P3 still needs evidence of material changes, wrapping and physical transport. |
| Locator and moisture | [Installed references](installed-evidence.md) cover a fixture under load and a paired water balance. | P3 preserves each model's own acceptance criteria. |

Three requested sources lack a reproducible project in this tree. The historical DS–01 yard has a [description](https://github.com/Mapped-Assembly/FormaRust/issues/118). The microquad was an alternative to the locator in [#124](https://github.com/Mapped-Assembly/FormaRust/issues/124). The [lab workbench](../fixtures/README.md) supplies furniture geometry only. A process-level lab example still needs its own inputs. For missing and retired projects, `sources` points to the context for the gap and `command` is `unavailable`. Recover the project and pin its inputs before treating it as runnable.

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

The checker never executes CSV commands. The execution workflow separately compares native, renderer-free WASM and rendered outcomes for the P1 examples. Catalog-wide runtime enforcement and removal of custom runners remain work under P2–P5.
