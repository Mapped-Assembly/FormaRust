# Shared material exchange (P1.6)

Build the native service with [MuJoCo](../../docs/physical-sandboxes.md) and set its shared library path. From the repository root, use a fresh output directory.

```sh
python scripts/test_material_exchange.py
python scripts/check_material_exchange.py target/release/forma-service fixtures/teams /tmp/exchange
```

Pass `--case split` to run one variant. Each directory contains the opening world, generated machine package, compressed session with observations, and report with proposals, grants, settled positions, reactions and replay verdict.

Two red handlers try to put two 600 g crates across a travel lane. Two blue handlers try to clear it for three construction robots. All seven robots and both passive free bodies exist at reset. The crates are movable stock, separate from the shelter components.

Both teams run the same deterministic Python policy. The fixture supplies drives, footprints, faces, budgets and target coordinates. Each round, handlers bid on aligned loads by distance gained, then approach cost. A central allocator rotates first choice and reserves each handler, load and swept region exclusively. Compatible pushes share a single native dispatch. FormaRust runs MuJoCo throughout transfer, retraction, travel, assembly and load testing.

A move requires measured bumper force during displacement, settling near the goal and release. Each successful push costs one credit. Re-observation can change the selected load or leave an agent idle. When bidding stops, measured stock and parked handlers constrain subsequent routes. No team or scene identifier selects behavior in the policy.

| Case | Expected observation |
| --- | --- |
| default | Six pushes with teammates working concurrently and a clear route |
| split | One crate starts farther across the lane. Opponents work concurrently and a detour remains |
| short | Blue has two credits. Five pushes leave a detour |
| broken | Suppressing a bumper collision must reject the first transfer |

The checker derives attribution and overlap from force and motion samples and checks native replay even for the negative control. The fixture requires over 0.2 s of simultaneous contact-driven motion for concurrency and over 100 mm of lateral travel for a detour.

Scope is bounded, fixed-facing pushes in parallel lanes before construction. Goals are supplied, with full state observations and centralized reservations. There is no learning, free-form grasping, or ongoing interference during the build. The existing deadline match remains separate.
