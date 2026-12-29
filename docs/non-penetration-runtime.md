# Stopping and resuming protected motion

[Issue #363, M3](https://github.com/Mapped-Assembly/FormaRust/issues/363)
uses the [continuous sweep](non-penetration-sweeps.md) to decide which
motion may become authoritative. Start with a [valid fit](non-penetration.md).
The original Aegis resting interference is still an error.
See [deterministic replay and restart](non-penetration-replay.md) to transfer
a running move between native and offline WASM.

## Kinematic scene commands

Pass the same revision-bound `SweepRequest` to `Scene::preview_motion`
and `Scene::advance_motion`. In WASM both methods take JSON strings and
return serialized reports. Preview runs the same code and discards the
candidate. Execution publishes only the regenerated endpoint.

| Result | Authoritative state |
| --- | --- |
| Full path verified | Apply the exact endpoint and increment the revision once. |
| Blocked with a useful certified prefix | Rebuild the shorter command, including interpolated shell vertices and their new pins. Sweep it again from the original scene. Commit only if the whole shorter segment passes. |
| No useful prefix, incomplete proof or failed recheck | Hold the prior scene and revision. |
| Invalid input, stale pins or invalid starting fit | Return a structured error without publishing. |

`sweep` always describes the original request, including the limiting rule,
bracket and witness. `recheck` describes the shortened segment when attempted.
The second sweep uses the remaining triangle query allowance. A blocked
prefix is held if its fraction is at most 0.00002 or its upper bound on
vertex travel is at most 0.001 mm. These thresholds limit tiny repeated
advances when the remaining path is renormalized. A fully verified retreat
has no minimum distance.

Use `accepted_fraction` and `resulting_revision` to consume the actual
decision. A partial advance leaves the original target unmet. Keep the same
command destination, refresh the revision and any skin pins from the accepted
pose, then submit it again after the obstacle moves. A reversal works the
same way. The editor clears undo and redo across a successful physical move
and retains command receipts.

The [rotating plate](../fixtures/non-penetration/rotating-plate.json) stops
at 0.22032546997070312, before the analytic 2 mm limit at 0.2203326066435.
Moving the plate 15 mm outward allows the same arm to finish the turn.
The Aegis tests also drive Pilot 01's forearm toward the chest and Pilot 02's
rear plate toward the forearm using the saved triangles. These are controlled
motions of the source faces. The complete fitted gait remains a separate trial.

## Guarded MuJoCo tasks

Use `forma-service guarded` with the MuJoCo feature or
`openGuardedRuntime(files, guard, wasmOptions?, engineOptions?)` in the
browser. Both start the task at a tick boundary. The runtime exposes only
guarded ticks and scene obstacle motion. Existing unguarded tasks have no
implicit mesh bindings. Interactive observation scopes cannot supply the
required joint interpolation and reject protected scenes on opening.

The [slide guard](../fixtures/non-penetration/guarded-slide.json) pairs the
[runtime slide](../fixtures/runtime-slide) with a 10 mm panel and an
external plate. The 1 mm shells require a 2 mm free gap. A 25 mm plate
position puts the slide's first limit at 12 mm. The scene geometry is the
declared clearance model, independent of MuJoCo's collision geometry.

```sh
cargo run --locked -p forma-service --features mujoco -- guarded \
  fixtures/runtime-slide/machine-package.json fixtures/runtime-slide/task.json \
  fixtures/non-penetration/guarded-slide.json
```

Send one JSON object per line. The native session writes one JSON response
per command. The matching browser methods return objects.

| Native request | Browser method | Result |
| --- | --- | --- |
| `{"op":"preview"}` | `preview()` | Trial the next tick and discard all candidate state. |
| `{"op":"tick"}` | `tick()` | Trial and commit one verified tick. |
| `{"op":"snapshot"}` | `snapshot()` | Read the current scene and execution, including receipts and measured feedback. |
| `{"op":"checkpoint"}` | `checkpoint()` | Save the running task at its last accepted tick. The native response wraps the string in `checkpoint`. |
| `{"op":"restore","checkpoint":…}` | `restore(text)` | Install a saved tick in a fresh matching session without stepping. |
| `{"op":"move_obstacle","request":…}` | `moveObstacle(request)` | Sweep an external frame while the task clock stays fixed. |

The host drives the clock. Stop issuing ticks when `accepted` is false.
The task stays running at the prior tick. Read `sweep` for the reason.
For the slide, 79 ticks commit before the next trial blocks at 0.158 s.
To withdraw the plate, use the current snapshot's scene revision.

```json
{"op":"move_obstacle","request":{"scene_revision":79,"interpolation":"linear_xyz","frames":[{"id":"plate","end":{"translation_m":[0.075,0,0],"rotation_xyz_deg":[0,0,0]}}]}}
```

Resume with `tick` on the same session. The next trial must pass again.
The slide finishes with one receipt at tick 328. The native and WASM tests
compare the resumed state against uninterrupted execution on each host.

## Contract and limits

- `bindings` maps every scalar position axis exactly once to a channel on
  an active protected frame or its ancestor. Use `translation_x`, `translation_y`
  or `translation_z` for millimetres and `rotation_x`, `rotation_y` or
  `rotation_z` for degrees. Set `reversed` for a negative axis. The initial
  measured position corresponds to the supplied local scene pose. Each
  target uses the measured displacement from that calibration.
- The contract covers linear, unwrapped local channels between measured
  endpoints. The author must bind every relevant surface and supply geometry
  and interpolation valid for the machine. Arbitrary free bodies, velocity
  drives, nonlinear sub-tick paths and engine-driven skinning have no such
  mapping here. External obstacles belong to the clearance scene. Moving one
  cannot rewrite a driven frame, its ancestors, its descendants or the
  MuJoCo model. Guard-level `errors` and `max_queries` apply to retries too.
- Each trial clones the complete Rust scheduler and steps isolated MuJoCo
  data. Only a verified whole tick may publish both. No fractional engine
  state is interpolated. A rejected tick discards command changes, velocities,
  solver history, constraints, held loads, inventory, dwell and completion.
  Simulation time advances only with the accepted engine state. Preview
  always returns `committed: false`.
- Feedback contains measured solver contacts, forces and penetration.
  The separate `sweep` contains mesh gap evidence. Either a solver failure
  or missing clearance evidence prevents publication. No committed receipt
  or successful edit can be inferred from a trial witness.

## Regression commands

```sh
cargo test --locked -p forma-core --test guarded_motion --test aegis363 --test sweep
cargo test --locked -p forma-service --features mujoco --bin forma-service guarded
bash scripts/build-studio.sh target/agent-studio.html
node scripts/aegis363/check-fit.mjs
node scripts/aegis363/guarded.mjs
```
