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
records new positive-force contacts and increases in overlap. Initial support
contacts remain subject to ordinary guards but do not automatically invalidate
motion. Geometry/body evidence is filtered to the trusted observation scope.
Unknown or truncated telemetry is not a clearance result.

Persistent holding remains active in the fork. Grasp loss is checked after
each accepted physics step. Hard faults retain precedence over a loss status.
Forecasts are bounded by 10,000 physics steps and 15 simulated seconds; budget
exhaustion is indeterminate, not a prediction that the action will fail.

## Credential-free validation

`prepare-trajectory-validation.py OUTPUT` creates separate experiment fixtures,
including an obstacle, a mechanism-mounted guard and a smaller-timestep budget
probe. Physical guard thresholds remain unchanged. It does not edit the frozen
P5 benchmark. When the recorded local V3 manifest is available, it also includes
held-object trials on the articulated arm and XYZ gantry.

Run `validate-trajectory.mjs native MANIFEST OUTPUT SERVICE_BINARY` and
`validate-trajectory.mjs wasm MANIFEST OUTPUT` after building both bindings.
Output directories must be new, preserving unsuccessful attempts. Matched
execution starts on the same live state that was copied by the forecast; the
browser checks the entire integration-state vector and scheduler before
execution, and native regression tests check full integration-state copying
and matched final vectors.

Discrete forecasts do not establish continuous clearance, contact intent,
hardware safety or task success. Contact-only outcomes must be reviewed rather
than relabeled as binary collision failures.
