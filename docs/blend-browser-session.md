# Chromium session regression for PR #233

This test isolates page lifetime in the offline Studio workbench. It uses the existing designs and native exchange example. It makes no new geometry assertions for #178.

## Run from the repository root

Use stable Rust with the wasm32-unknown-unknown target, wasm-bindgen-cli 0.2.108, Node with npm, and an isolated Python environment with Playwright and no CAD packages. Install Chromium with `python -m playwright install chromium --only-shell` or set `CHROMIUM` to a local executable. Keep the browser build and flags identical across comparisons.

```bash
cargo run --locked -p forma-core --example blend_exchange -- target/blends178
FORMA_WORKBENCH=1 bash scripts/build-studio.sh target/Blends.html
python -I scripts/verify-blends.py target/Blends.html target/blends178 \
  --session-log target/edits.jsonl --rounds 2 > target/edits.json
python -I scripts/verify-blends.py target/Blends.html target/blends178 \
  --session-log target/loads.jsonl --rounds 2 --load-only > target/loads.json
```

Use a new log path for every run. The default session order is persistent then fresh. Each arm launches its own Chromium process. Persistent uses one page and offline context across all rounds. Fresh closes the page and its isolated context after each design, keeping the browser alive. A fresh page can reuse GPU resources or a renderer process. Each case still saves and reopens on the same page. No garbage collection or mid-run resets are requested.

The edit path rebuilds the fillets, verifies the saved binding sequence and compares browser STEP bytes to native before and after reopen. Existing viewport, rejection, undo, redo and resize checks run on their designated cases. The load-only path opens the native JSON and checks the same exports, saved bindings and reopen without constructing fillets or testing rollback. For a shorter comparison, append `--cases duo tapered-l mixed pyramid boss` to both commands. Duplicate case names are allowed.

## Compare completed runs

From the same checkout, run the standard-library reader on each paired trace. It checks both page lifetimes, operation order, target IDs, completed samples, native SHA-256 values and matching edit counts and bindings. It rejects a partial control or missing footer. A failed trace stays useful for debugging even when the summary command rejects it.

```bash
python -I scripts/summarize-blend-session.py target/loads.jsonl target/blends178
python -I scripts/summarize-blend-session.py target/edits.jsonl target/blends178
```

Compare the same round and workload across modes. Round summaries use only case-completion samples. The verifier's sampled peaks also include earlier phases. Unavailable RSS is null. No machine-specific memory ceiling is imposed. To capture Chromium stderr on Linux, prefix the verifier command with `DEBUG=pw:browser` and redirect stderr to a separate file.

## Historical order

The last pre-fork commit in #233, `9a35ab89088cab9f38038cfa2fc5ef5ccf2d480e`, has the following 34-case order. The PR head adds five designs at the front. Use a separate checkout and rebuild **both** HTML and native references there to test the earlier implementation. Run the extended verifier from the patched checkout. The 34 source fixtures are identical between these revisions.

```bash
python -I scripts/verify-blends.py "$HISTORICAL/target/Blends.html" "$HISTORICAL/target/blends178" \
  --session-log target/pre-fork.jsonl --rounds 2 --cases \
  notch plinth cross-crest cross-valley terrace duo three-roofs tapered-l mixed pyramid \
  boss variable bore junction corner rail oblique ring-chain rail-chain ridge valley \
  network crown trough tee cross passage equal-tee equal-cross reentrant asymmetric loop split angled-tee
```

Use `--mode persistent` or `--mode fresh` to isolate an arm or reverse their order with separate logs. Omit all session options to repeat without probes. Legacy `--batch-size 6` restarts the browser, so it cannot be combined with a session log.

## Reading a failure

Each JSONL record is flushed. Start records identify the HTML digest, browser version, case sequence and rounds. Compare by round, zero-based index and phase. The last phase before a crash is the operation in progress, which may differ from its cause. A page crash and corresponding target crash can describe the same event. Look for target ID, status and error code. A timeout, JS exception or parity mismatch alone does not establish a renderer crash. Each failing arm stops at the first failure. The paired control still runs and the command exits unsuccessfully. No failed step is retried.

- Samples at ready, loaded, edited and complete cover V8 heap and backing storage in bytes, DOM documents, nodes and listeners, exported WASM memory capacity in bytes, canvas count, WebGL2 buffer calls, cumulative upload traffic, context losses and object URL calls. Workers are outside the page probe. Capacity, upload traffic and live allocations are different quantities.
- Chromium supplies process IDs and CPU time in seconds. Where Linux procfs permits, each entry includes RSS and high-water RSS in KiB, threads and open descriptor counts. Sampled RSS peaks sum processes by type including spare renderers and can count shared pages repeatedly. Missing counters are unavailable. GPU process RSS does not measure VRAM.
- Check matched completion points across rounds. Delayed URL revocation, undo history, allocator reuse and normal GC can change the numbers. For a suspected leak, reproduce the growth at the same case and phase, compare fresh pages and load-only runs, then isolate the retaining owner. A single peak is insufficient.
- The JSON report lists sampled peaks and case hashes. Success requires every planned case in order, native byte equality, binding parity, no page errors, no network attempts, no observed WebGL context loss and no crashes. If a failure occurs, retain the log, native references, HTML digest, browser stderr and host memory-pressure evidence.

## Why the loader disposes the wait result

With Python Playwright 1.62.0 and Chromium 151.0.7922.138, a discarded `wait_for_selector` result held the old feature-tree button alive after each reload. Chromium still reported the detached buttons after forced collection. A locator visibility wait showed the same retention in that environment. Explicitly disposing the returned element handle removed the accumulation. The runner only needs the visibility barrier. This finding concerns the automation client and does not establish why the two #233 renderers crashed.

## Failure-path smoke test

Run `python -I scripts/test-blend-session.py target/Blends.html target/blends178` separately. It first checks for retained feature buttons after three load/reopen rounds using forced GC and Chromium’s detached DOM inspection. It then deliberately crashes a disposable renderer during a CDP call, verifies that the control still runs, then corrupts a temporary copy of a native STEP reference by one byte and requires both arms to fail. Exclude this test from stability counts.

## Nightly monitoring

[Offline Chromium blend sessions](https://github.com/Mapped-Assembly/FormaRust/actions/workflows/blend-session.yml) runs at 07:23 UTC and supports manual dispatch. The workflow on main checks out dev once and writes the tested SHA to the summary and artifact. A PR targeting dev tests its merge tree. Workflow PRs targeting main test dev. PRs exercise five designs per workload. The full run uses three rounds of all 39 designs per mode for each of the two workloads, or 468 case executions at this revision. Repetitions never reset the persistent page.

The 14-day artifact includes the revision, versions, STEP files, paired results, JSONL phase records, browser stderr, per-round summaries, and available Linux memory and pressure counters. Failed jobs also keep the HTML if the build completed. The intentional crash is isolated in the fault test log. Timing out either workload fails the job. Compare completion samples against the same revision and workload before attributing a memory change. Track recurrence and any crash evidence under #248.
