# Inventory-fed spacer forming (#81)

The die starts empty. Two 20 g stock pieces, A and B, start on the same
magazine floor 100 mm upstream. In one continuous MuJoCo world the rear
indexer pushes B against A, the ram feeds A, a side shoe seats it against
the stop, a punch compresses it, and a separate probe gauges it. After
release the ram pushes A onto the output tray, then withdraws. B follows
through the same tooling and pushes A farther along the tray.

This is a native simulation of a new cell. It uses the 38 × 32 mm footprint,
40 mm locating gap and 12 mm finished height from the [locator study](golden-epic-locator.md).
The original assembly, certified lateral load, preloaded comparison and host
handoff remain separate regression controls. The new tooling is supplied.
No load certificate from that study transfers to this press.

## Model and acceptance protocol

- [MJCF](../fixtures/production/locator/forming.xml) has two free roots and seven
  force-limited servo axes. Each stock piece has a rigid lower plate and a
  top plate linked by a passive yielding web. The web uses MuJoCo's axial
  spring with 4,000 N/m stiffness, 1 mm yield displacement and 6 N·s/m damping.
  The solver retains plastic deformation after unloading. This is a lumped
  compression model for pre-sized stock. It does not simulate cutting from
  bar, material fracture, local stress or a validated hardware process.
- The [capability catalog](../fixtures/production/locator/forming-order.json)
  gives the FormaRust planner a two-part goal. The [controller](../crates/forma-core/src/locator/forming.rs)
  checks raw height (16 ± 0.1 mm), support and location, chooses the front
  piece by measured X and reserves its ID. Each operation reconciles measured
  stock against the first proposed transition. Failure leaves the active ID
  reserved. Inventory is local to the experiment.
- A single [native engine](../crates/forma-service/src/physics/spacer.rs)
  advances 1 ms per tick. Only actuator commands change during a trial. No
  reset, object replacement, attachment, pose write or contact-filter change
  is used for transfer or retry. Discontinuous time, solver warnings and
  penetration above 0.25 mm abort the trial.
- Require die support, seating force and stop contact, within 2.2 mm along
  X, 2 mm along Y and 1° from nominal. Check both punch and die above 3 N
  and loaded thickness below 11.3 mm. With the punch retracted require
  12 ± 0.15 mm. The probe must independently read 11.8–12.1 mm at 0.18–0.27 N.
  Check the free height again after probe withdrawal. A finished receipt
  requires ram-driven ejection, a released part on the tray and retained
  dimensions for **every** delivered ID. The acceptance dwells span 50
  consecutive solver ticks each.
- A lowered gate obstructs the feed. Stall detection requires 40 consecutive
  ticks of ram and gate loads above 1 N, following error above 0.5 mm and
  less than 0.003 mm movement per tick. Back off 10 mm, verify separation,
  raise the gate, verify clearance and retry the same ID once. The disabled
  recovery and stuck-drive controls must match the recovered trajectory
  exactly through detection.

## Recorded results

| Case | Simulated seconds | Finished | Observation |
|---|---:|---:|---|
| clean | 16.270 | 2 | Both free heights 12.000 mm rounded |
| jam | 17.213 | 2 | A stalls, unloads, clears and retries |
| late-jam | 17.213 | 2 | B retries with A already on the tray |
| blocked | 1.389 | 0 | Recovery disabled, ram still loaded at 2.000 N |
| stuck | 1.936 | 0 | Ram unloaded, gate failed to lift, no retry |
| no-press | 4.646 | 0 | Probe reads 15.870 mm, no permanent compression |
| no-stop | 2.800 | 0 | X offset 4.992 mm prevents pressing |
| restored | 16.620 | 2 | Retract the stop and return it before feeding |

The first jam was detected at tick 1,389. A was unloaded at 1,676 and clear
of the gate at 1,936. At 4,381 its thickness under load was 11.021 mm.
The probe read 11.935 mm at 5,589. A reached verified output at 9,190 and
B at 17,213. Recovery added 943 simulated milliseconds to the batch.
See [event records](../evidence/golden-epic/locator/forming/) for unrounded
readings, model, order and replay digests.

## Reproduce on Linux

Use the [native service setup](../.github/actions/native-service/action.yml)
for Python 3.12, MuJoCo 4.1.0, MUJOCO_DYNAMIC_LINK_DIR and LD_LIBRARY_PATH.
From the repository root run

```sh
cargo build --locked --release -p forma-service --features mujoco
target/release/forma-service spacer-cell jam
python scripts/check-spacer-cell.py target/release/forma-service /tmp/spacer-cell
```

The CLI reports the measured status, including expected failures. Add
`--trace` for per-tick arrays of applied controls in actuator order (mm),
qpos and plastic coordinates (engine units). The [checker](../scripts/check-spacer-cell.py)
runs all eight cases and drives a fresh MuJoCo instance per replay using only
those controls. It checks all positions and plastic coordinates at every tick
within 1e-10, remeasures contact forces and rejects inconsistent material
histories. CI retains the reports and compressed traces in
`spacer-cell-traces`. Trace SHA-256 covers the uncompressed compact JSON.
