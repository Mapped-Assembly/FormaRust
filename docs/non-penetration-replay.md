# Deterministic guarded replay and restart

[Issue #363, M4](https://github.com/Mapped-Assembly/FormaRust/issues/363)
covers [guarded position moves](non-penetration-runtime.md). A save point
is an accepted physics tick within an unfinished move. A fresh host can
continue from that tick even if the previous attempt to advance was blocked.
No prefix is replayed. Individual collision queries finish within a trial.

## Save on one host and continue on another

Start both hosts with the same machine, task, model, starting scene and
guard. The receiving session must still be at tick zero with no obstacle
edits. Keep the checkpoint string opaque. Parsing and re-encoding its nested
numbers in JavaScript can change integration words.

- **Native** — Send `{"op":"checkpoint"}` to `forma-service guarded`.
  Keep the response's `checkpoint` string. Send that string in the
  `checkpoint` field of a fresh session's `{"op":"restore","checkpoint":"…"}`
  command. A successful restore returns `{"restored":true}`.
- **Browser** — Use `const saved = run.checkpoint()` and
  `fresh.restore(saved)` on instances returned by `openGuardedRuntime`.
  The browser can consume the native string and vice versa.
- **Rust** — Create a restartable task with `GuardedExecution::start`.
  `GuardedExecution::new` accepts a pre-existing scheduler and lacks the
  original task binding. The host stages the integration vector on separate
  MuJoCo data and supplies measured feedback to `restore` before publishing
  the candidate.

Read `snapshot().accepted_tick` after restore. The next `tick()` recomputes
the sweep from this state. Compare `start_tick`, `resulting_tick` and
`committed` on the report. Preview can project the next tick while leaving
the accepted counter unchanged. A blocked or unresolved trial stays at the
prior tick. A verified obstacle edit changes the scene revision independently
of this counter.

The `forma.guarded-motion/1` envelope binds the original inputs, initial axis
calibration, guard, timestep and MuJoCo 4.1.0 integration ABI. It preserves
the scheduler cursor, receipts, control and dwell state, scene revision,
independent obstacle poses and the complete `mjSTATE_INTEGRATION` vector
(mask 32767). The host rebuilds observations on scratch data and reinstalls
the saved solver state after forward dynamics. Rust verifies the cursor,
reconstructs driven frames from measured positions and checks the restored
fit with the original bounds. Failure leaves the destination unchanged.

Use trusted inputs and saves. The SHA-256 digest detects corruption and
does not authenticate the producer. The supported profile is a running,
single-machine simulated position task after at least one accepted tick.
Interactive, cyclic, compound, grasp and contact-controlled tasks are outside
this checkpoint profile. The existing guided HTML dwell format is unchanged.

## Decision policy

The model supplies one fixed timestep for both hosts. These regressions use
2 ms and never derive a step from wall time or display cadence. The
[continuous sweep](non-penetration-sweeps.md) visits rules by ID and
orients each pair by surface ID. Feature ID and original triangle index
determine face order. The earliest witnessed upper bound wins, with the
lexically first rule winning exact ties. The safe fraction takes the minimum
certified prefix across rules. `surface_ids` is the sorted limiting pair.
Witness features, triangle offsets and points still follow the authored A/B
order. Triangle streams and action sequences retain their semantic order.

Each sweep allows 2,000,000 BVH node visits, 250,000 candidates and at most
250,000 narrow-phase queries. The input may reduce the query limit.
Both hosts cap it before conversion to platform-sized counts. An exhausted
proof returns `unresolved` even if another rule already found a block.
No time-based timeout can grant clearance.

## Reproduce the comparison

Use the same dependencies as [the execution workflow](../.github/workflows/execution.yml).
Set `MUJOCO_DYNAMIC_LINK_DIR` and `LD_LIBRARY_PATH` to the directory
containing the native MuJoCo 4.1.0 library on Linux. Install Rust's
`wasm32-unknown-unknown` target, wasm-bindgen CLI 0.2.108, Node 22 and
Python with Playwright Chromium.

```sh
cargo build --locked -p forma-service --features mujoco
bash scripts/build-browser.sh
npm ci --prefix bindings/browser
export AEGIS363_REPLAY_OUT="$PWD/target/guarded-replay/inputs"
cargo test --locked -p forma-core --test aegis363 replay_inputs
python scripts/portability/guarded_replay.py "$AEGIS363_REPLAY_OUT" target/guarded-replay
node scripts/aegis363/guarded.mjs
```

For each input, each host runs three independent baselines, one permutation,
one same-host restart and one restart from the other host's baseline save
at tick 12. Restarts close the prefix process or page and open a fresh
destination. Chromium loads local modules and disconnects before creating
the runtime. The display checks consume detached snapshots. They compare
no drawing with a masked, coarser SVG view every ninth tick and a full
Canvas 2D view every fourth tick, with different moving cameras.

| Input | Last tick before hold | Limiting rule | Final accepted tick |
| --- | ---: | --- | ---: |
| Coincident slide limits | 79 | mount | 328 |
| Zero query allowance | 79 | mount, unresolved | 79 |
| Two-axis clear move | — | — | 318 |
| Rotating plate | 36 | clearance | 206 |
| Pilot 01 forearm and chest | 106 | clearance | 355 |
| Pilot 02 rear plate and forearm | 94 | clearance | 355 |

The Aegis inputs are controlled crossings of the original source faces.
They do not certify a corrected full gait. Blocked trials repeat at the
same tick before a separately verified withdrawal. The exhausted case
must remain held without a receipt. Each completed trial earns one receipt.

The [checked-in policy](../fixtures/non-penetration/replay-policy.json)
pins stop ticks, rule and pair IDs, final ticks and absolute comparison
bounds. Every ordered decision, tick, revision, work count and witness ID
must match the first native trace exactly. The comparison allows at most
`1e-12` s in time, `1e-10` in normalized fractions, `1e-7` mm in geometry
and `1e-8` mm or degrees in axis positions. These are reporting tolerances.
They cannot turn a failed proof into accepted movement.

The `guarded-replay` CI artifact contains the generated inputs, complete
case definitions, opaque baseline checkpoints and a compressed JSON trace
per trial. `report.json` records maximum absolute differences by unit,
the observed stop and end ticks, display counts, checkpoint source hashes
and the first failing check, if any.
