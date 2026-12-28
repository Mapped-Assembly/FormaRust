# Evidence inputs for CI

The FormaRust checkout steps in `ci.yml`, `execution.yml` and
`openforma-adapter.yml` keep the source tree and exclude the evidence archive
by default. The non-cone patterns are ordered. Start with `/*`, exclude
`!/evidence/*`, then include individual paths. With sparse paths set,
`actions/checkout@v4` requests `blob:none` automatically. The pinned
OpenIndustries checkout and workflows that use the archive are unchanged.

| Job | Evidence needed |
| --- | --- |
| Rust validation and installed adapter | The same Python regression suite reads six guided directories, the 5108 agent fixture and two compressed logs. Rust tests also compile in the failed assembly turn. |
| Linux and Windows portability | Source, fixtures and pinned external packages suffice. |
| Physics | Guided assembly and CAD constraints for offline checks, the native session from `fixtures/grasp-gantry/cases.json`, the contact input index and hold policies for trajectory trials. |
| Full closure replay | Remaining contact blobs and the compressed WASM reference summary. |

## Adding an input

1. Find every job running the reader. Add an anchored file path or a narrow directory under the appropriate checkout step. Keep the shared Python test inputs in both validation and adapter lists. Keep compilation inputs available to every job building that target.
2. For trajectory trials, update the required cases in `scripts/prepare-trajectory-validation.py` and the content index. The CI-only `--sparse-checkout` flag expands the selected fixture and session digests in one batch. Ordinary local runs read the files already on disk.
3. For replay-only data, extend the sparse add **after** the PR change check in `execution.yml` and include the source path in that check. Keep fetch depth two so the comparison with the merge commit's first parent works. Keep missing inputs fatal.
4. Test an ordinary change and a replay-triggering change from clean trees. Check the 13 trajectory trials and both 21-case replays. Use `git sparse-checkout list` to inspect the active patterns. Leave workflows that require unrestricted archive access on full checkouts.

## Local checkout measurements

| Checkout | Git pack MiB | Disk MiB including Git | Git seconds |
| --- | ---: | ---: | ---: |
| Full, depth one | 685.76 | 1,565.9 | 28.80 |
| Portability | 2.31 | 13.0 | 0.76 |
| Validation or adapter | 3.15 | 15.2 | 0.77 |
| Full, depth two | 685.76 | 1,565.9 | 32.80 |
| Physics through trajectory inputs | 9.66 | 28.8 | 2.17 |
| Physics including full replay | 20.07 | 50.0 | 3.06 |

These are single local runs over Git's file transport with a filter-enabled
bare server. Depth-one pairs used 0a479eb. Depth-two pairs used the same
local child of that commit containing the physics checkout changes.
The two physics rows include all earlier fetches. Transfer savings are
relative to the same depth. Hosted runner times vary with network and cache.

To repeat, use a fresh repository per run, add the same remote and export
`GIT_TRACE_PACKFILE` to a new absolute path **outside** the checkout. Fetch
the same ref with `--no-tags --depth=1` (or 2 for physics). For sparse runs
add `--filter=blob:none`, set `core.sparseCheckout=true` and put the
workflow patterns in `.git/info/sparse-checkout` before checking out
`FETCH_HEAD`. Keep tracing during sparse additions. Measure the trace with
`wc -c` and the checkout with `du -sB1 .`. Time fetch through checkout plus
the extra Git commands. Exclude fixture decompression, builds and simulation.
The trace measures received Git pack payloads, excluding transport overhead.
Delete it after counting because it contains repository data.
