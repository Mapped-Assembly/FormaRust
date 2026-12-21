# P5.4: bounded trajectory forecasts

`check_trajectory_feasibility` forecasts one authorized package movement or
Cartesian goal at an exact epoch and runtime revision. It uses the existing IK,
`Execution::fork_preview`, ordinary dispatch, scheduler and physical guards.
Native uses `mj_copyData`; browser uses the complete integration-state copy
capability and returns unavailable if that capability is absent.

The query does not execute the proposal on live state or plan a path. Repeated
queries at the same revision are deterministic. Predicted faults are nested
forecast evidence, not live transport faults; Goose may inspect alternatives
after a predicted collision.

Every physics sample supplies `contact:<JSON geometry pair>` and
`penetration_pair_mm:<JSON geometry pair>`, with completeness flags. The forecast
records new positive-force contacts and increases in overlap. For each reported
pair, peaks span every sampled step of the preview, including samples before
the first change. The initial state is reported separately. Initial support
contacts remain subject to ordinary guards but do not automatically invalidate
motion. Geometry/body evidence is filtered to the trusted observation scope.
Unknown or truncated telemetry is not a clearance result.

Persistent holding remains active in the fork. Grasp loss is checked after
each accepted physics step. Hard faults retain precedence over a loss status.
Forecasts stop at 10,000 physics steps or 15 simulated seconds. If the action
is still running, the status is `preview_budget_exhausted`, `receipt_status` is
`unknown` and `fault_diagnostic` is null. A terminal outcome on the last
permitted step retains its actual receipt.

## Credential-free validation

`prepare-trajectory-validation.py OUTPUT` creates separate experiment fixtures,
including an obstacle, a mechanism-mounted guard and a smaller-timestep budget
probe. Physical guard thresholds remain unchanged. It does not edit the frozen
P5 benchmark. It restores three recorded sessions and their models from the
repository's P5.3 input blobs, checks their hashes and applies the recorded
V3 hold-2n policies. The two articulated-arm lifts, gantry lift and carried
payload collision are required. Missing inputs fail preparation.

Run `validate-trajectory.mjs native MANIFEST OUTPUT SERVICE_BINARY` and
`validate-trajectory.mjs wasm MANIFEST OUTPUT` after building both bindings.
Both hosts run 13 cases each. The browser also checks each reported peak
force against raw execution samples up to the preview limit.
Output directories must be new, preserving unsuccessful attempts. Matched
execution starts on the same live state that was copied by the forecast; the
browser checks the entire integration-state vector and scheduler before
execution, and native regression tests check full integration-state copying
and matched final vectors.

Discrete forecasts do not establish continuous clearance, contact intent,
hardware safety or task success. Contact-only outcomes must be reviewed rather
than relabeled as binary collision failures.
