# P5.1: retained physical fault diagnostics

Diagnostics are evidence from a **rejected physics sample**, not a new
authoritative observation. `sample_time_s` identifies that rejected sample;
`last_valid_time_s` identifies retained validated feedback. Interactive
observation and further actions remain unavailable after a terminal fault.
Reading the diagnostic does not step, retry, clear or resume the runtime.

Penetration reports include the configured limit, measured global maximum,
geometry pairs exceeding the limit, and aggregate normal force across all
contacts for each pair. Missing/incomplete force telemetry is `null`, not zero.
The contact pair order is canonical. At most 32 violating pairs are retained,
with counts and a truncation flag. Pair identities require both geometries to
be in the trusted scope. Body identities are scene object IDs authorized by
that same host request; unscoped bodies are `null`. Limited-joint details are
withheld from scoped callers. Interactive WASM fault snapshots apply the same
projection and do not present stale feedback as current physical state.

## Reproduction (no inference)

Build the native service with `--features mujoco`, the browser binding using
`scripts/build-browser.sh`, and install pinned browser packages with `npm ci
--prefix bindings/browser`. Restore the original P5 fixture assets and recorded
sessions from the retained baseline. Do not regenerate layouts or substitute
successful trials for failed trials.

```sh
python scripts/replay-grasp-diagnostics.py \
  target/debug/forma-service /path/to/p5/live /new/native-results
node scripts/test-grasp-diagnostics.mjs \
  /path/to/p5/live /new/native-results /new/wasm-results
python scripts/test-grasp-diagnostic-scope.py \
  target/debug/forma-service /path/to/p5/live /new/native-scope
FORMA_SCOPE_TEST=1 node scripts/test-grasp-diagnostics.mjs \
  /path/to/p5/live /new/native-results /new/wasm-scope
cargo test --locked -p forma-core --test fault-diagnostics
```

The scope-negative tests use a separate in-memory/temporary authorization
request, withholding the table geometry; original fixture files remain intact.
The native replay checks all 12 outcomes, including the eight guard failures
and the existing successful trial. It compares all prior output fields using
the baseline replay tolerances (relative `1e-9`, absolute `1e-8`) and checks fault
receipt times/revisions exactly.

The WASM test dispatches the recorded motion goals through the shared IK solver,
then sends its joint targets through the normal scheduler. Recorded rejected
commands do not step physics and are skipped in this physical comparison.

## Cross-host limitation

The original P5.1 native pin was MuJoCo **3.3.7**; the browser pin was **4.1.0**.
Do not claim numerically identical cross-host trajectories, forces or fault
times: the SO-101 replays demonstrate differences. The test reports
`exact_native_parity: false` and the measured deltas independently of its
diagnostic-schema, identity and terminal-enforcement checks.

To check that diagnostics have not changed WASM physics, also build the P5
browser binding at `c6d6da7161f40572bd0907fa8d2b426ad4ec5ca6`, run the test with
`FORMA_BASELINE_CAPTURE=1`, `FORMA_BROWSER_MODULE` pointing to that binding's
file URL and `FORMA_BROWSER_WASM` pointing to its compiled module. Compare using:

```sh
python scripts/compare-grasp-wasm-baseline.py \
  /new/wasm-baseline /new/wasm-results /new/wasm-comparison.json
```

That comparison requires exact equality of all preexisting receipts and final
body transforms/timestamps. Engine pins and physical limits are unchanged.
