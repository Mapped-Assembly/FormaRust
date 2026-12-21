# P5.4 — generic trajectory feasibility

Tested implementation: `794a2c344a50fd9efad9a546131604556e744b3b`. No inference or provider calls.
## Scope and interpretation
Matched forecast and ordinary execution begin at the same integration state. Native MuJoCo is 3.3.7; WASM is 4.1.0. Cross-engine numerical equality is not claimed. An adverse outcome is a terminal fault, noncompleted action, or latched grasp loss. Contact changes alone are advisory, not a collision-intent classifier. Budget exhaustion is indeterminate; unreachable IK and authorization rejections are separate from binary prediction accuracy. These are exploratory fixtures and recorded P5 cases, not an independent held-out benchmark.
## Prediction results

|Host|Matched|TP|TN|FP|FN|Accuracy|Indeterminate|Authorization rejection|IK rejection|
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
|native|9|4|5|0|0|100.0%|1|2|1|
|wasm|9|4|5|0|0|100.0%|1|2|1|

## Every final case

The obstructed path hits the unchanged joint-excursion guard. The mechanism-mounted rail guard produces jaw/rail contacts and a timeout, rather than a hard penetration fault. The carried-object obstacle contacts `payload_geom` and causes latched grasp loss on both hosts. The articulated-arm failure also loses its grasp; its movement receipt still completes. Both held-object reference lifts complete without loss.

All three detour segments are individually forecast before execution. The table shows the final segment; full segment results and the complete path are retained in the raw traces and GIF.

|Host / case|Forecast|Actual receipt|Loss predicted / actual|Steps predicted / actual|Peak forecast mm|Preview / execution wall seconds|
|---|---|---|---|---|---:|---|
|native / gantry-unobstructed|completed_with_contact_changes|completed|False / False|2352 / 2352|0.08423|0.3469 / 0.4742|
|native / support-contact|completed_with_contact_changes|completed|False / False|101 / 101|0.08423|0.0125 / 0.02332|
|native / obstructed-intermediate|predicted_physical_fault|faulted|False / False|841 / 841|0.1257|0.1056 / 0.1852|
|native / alternative-around|completed_without_observed_contact_changes|completed|False / False|1852 / 1852|0.03989|0.219 / 0.4778|
|native / robot-self-collision|preview_action_not_completed|timed_out|False / False|6000 / 6000|0.5328|0.9923 / 1.338|
|native / unreachable-endpoint|ik_not_established|not_executed|— / —|— / —|—|0.001192 / —|
|native / stale-revision|rejected|not_executed|— / —|— / —|—|0.0001997 / —|
|native / unauthorized-action|rejected|not_executed|— / —|— / —|—|0.0003586 / —|
|native / preview-step-budget|preview_budget_exhausted|timed_out|False / False|10000 / 24000|0.5328|1.589 / 3.984|
|native / held-failure-5101|predicted_grasp_loss|completed|True / True|439 / 439|1.619|0.2347 / 0.3945|
|native / held-reference-5105|completed_with_contact_changes|completed|False / False|456 / 456|0.4663|0.2555 / 0.449|
|native / held-gantry-reference|completed_with_contact_changes|completed|False / False|735 / 735|0.57|0.1973 / 0.4439|
|native / carried-payload-collision|predicted_grasp_loss|completed|True / True|744 / 744|0.8695|0.1941 / 0.4058|
|wasm / gantry-unobstructed|completed_with_contact_changes|completed|False / False|2352 / 2352|0.08423|0.7107 / 0.67|
|wasm / support-contact|completed_with_contact_changes|completed|False / False|101 / 101|0.08423|0.04363 / 0.03038|
|wasm / obstructed-intermediate|predicted_physical_fault|faulted|False / False|839 / 839|0.1496|0.2692 / 0.2687|
|wasm / alternative-around|completed_without_observed_contact_changes|completed|False / False|1852 / 1852|0.03989|0.4159 / 0.5417|
|wasm / robot-self-collision|preview_action_not_completed|timed_out|False / False|6000 / 6000|0.5337|2.317 / 2.486|
|wasm / unreachable-endpoint|ik_not_established|not_executed|— / —|— / —|—|0.003778 / —|
|wasm / stale-revision|rejected|not_executed|— / —|— / —|—|0.001193 / —|
|wasm / unauthorized-action|rejected|not_executed|— / —|— / —|—|0.0009794 / —|
|wasm / preview-step-budget|preview_budget_exhausted|timed_out|False / False|10000 / 24000|0.5349|3.528 / 12.02|
|wasm / held-failure-5101|predicted_grasp_loss|completed|True / True|439 / 439|1.582|0.2937 / 0.3609|
|wasm / held-reference-5105|completed_with_contact_changes|completed|False / False|456 / 456|0.4547|0.3471 / 0.4141|
|wasm / held-gantry-reference|completed_with_contact_changes|completed|False / False|735 / 735|0.5705|0.2834 / 0.3316|
|wasm / carried-payload-collision|predicted_grasp_loss|completed|True / True|743 / 743|0.5707|0.3048 / 0.3472|

![Measured steps and penetration](media/measurements.png)

## Recorded-state comparison

![Obstructed and successful alternative](media/obstacle-vs-alternative.gif)

GIFs render measured native scalar joints and free-body poses only, with no physics stepping or interpolation. An ended clip holds its last valid recorded pose. The detour consists of three separately forecast and executed package movements, not an automatically generated path.

## Audit and verification

- Native/WASM contact and penetration keys were checked against emitted feedback. Scoped evidence withholds undeclared geometry names; hard guard scope is unchanged.
- Native full integration-copy tests include controls, velocity, activation, warmstart and auxiliary state. Repeated previews preserve the live state and scheduler; a matched actual execution reaches the identical native integration vector.
- Browser trials compare the full integration-state vector, scheduler and observation before and after repeated previews.
- Canonical scheduler logic is shared; persistent hold loss is sampled after every accepted physics step. Existing physical limits remain unchanged.
- Real Goose regression verifies that a predicted physical fault does not terminate the session and a later wait still works.
- Workspace tests/clippy, native tests/clippy, WASM build, Goose tests/clippy and browser physical/integration-state/package regressions are retained in `logs/`.

## Measurement limits and retained attempts

Peak forecast penetration includes every sampled step, including a rejected terminal sample. WASM actual peaks use detached raw step telemetry. Native live observation traces omit raw penetration; no native actual peak is invented. Native actual step counts use elapsed sample time divided by the model timestep, including the rejected fault sample where present. Native rendering observations are recorded at 20 ms. Wall timings are single-process measurements, not latency distributions. All `attempt-*` directories are retained, including earlier harness versions; only the selected final attempt contributes to the table. Initial verification also encountered a mock-fixture failure (missing bilateral participant telemetry; retained as `trajectory-tests-attempt-1.log`) and a WASM packaging path failure (`target/wasm32-unknown-unknown/release/forma_wasm.wasm` missing when using an external target directory). The fixture was corrected and the build target linked before successful checks. The frozen P5 benchmark is not modified. New obstacle fixtures and their pins are separate experiments; reused held-object fixtures reference the V3 evidence.
