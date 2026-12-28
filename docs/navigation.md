# Mobile navigation preview

The first slice of [Golden Epic #132](https://github.com/Mapped-Assembly/FormaRust/issues/132) answers whether a free body has a geometric path to an XY goal in the initialized scene. It never moves the body, issues a command or changes shared reservations.

With the native MuJoCo 4.1.0 environment configured, run the [self-contained headless example](../crates/forma-service/tests/navigation.rs) with the following command.

```sh
cargo test --locked -p forma-service --features mujoco --test navigation
```

For your own model use the same artifact-pinned configuration as native execution and a request file like this one. All distances are in metres. The bounds describe a rectangular area you assert is traversable and supported, subject to the obstacles in the model.

```json
{
  "body": "cart",
  "search": {
    "bounds": {"min": [-2, -2], "max": [2, 2]},
    "goal": [1.03, 0],
    "resolution": 0.1,
    "clearance": 0.05,
    "max_expansions": 5000
  }
}
```

```sh
cargo run --locked -p forma-service --features mujoco -- navigate configuration.json request.json
```

## Reading the result

The CLI reports the snapshot, native joint metadata (MuJoCo type IDs and flattened range pairs), and a plan. Inspect `plan.status` even when the command succeeds.

| Status | Meaning |
| --- | --- |
| `found` | The polyline in `plan.waypoints` connects the measured origin to the requested goal. |
| `blocked_start`, `blocked_goal` | The footprint plus margin cannot fit at that endpoint. |
| `no_grid_path` | Search exhausted this lattice. A finer resolution or less conservative approximation might admit a path. |
| `budget_exhausted` | Search stopped at the expansion limit or the internal work cap. Reachability remains unknown. |
| `invalid_input` | Check bounds, endpoints, resolution, clearance and search limits. |

Invalid models and unsupported geometry produce a command error. Search permits up to 10,000 projected obstacles and 100,000 expansions, with expansions times obstacle count capped at five million.

## Assumptions

- The native adapter reads world transforms after initialization. It includes rigidly attached geometry in the carrier radius. Separate objects remain obstacles even when touching the carrier. Visual primitives are included conservatively.
- The carrier translates at fixed height. A disc encloses its projected boxes. Other primitives overlapping its height become axis-aligned rectangles. Expanding those rectangles by radius plus clearance can reject narrow passages. Horizontal upward planes serve as ground. Meshes, height fields, flexes and tilted planes are unsupported.
- Rust checks the direct segment first, then uses eight-neighbour A* with deterministic ties. Every edge, including the final connection off the lattice, is checked against closed expanded rectangles.
- The preview assumes static obstacles and free XY translation. Support continuity, steering, braking, force limits, live state revisions, in-flight replanning and reservation replacement remain separate milestones. Discard the preview when the scene changes.
