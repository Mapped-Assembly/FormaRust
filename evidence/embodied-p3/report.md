# FormaRust P3 — authenticated physical execution results

PR: https://github.com/Mapped-Assembly/FormaRust/pull/56; branch `feat/embodied-p3-actions`, target `dev`. Epic #52. Not merged.

Tested initial implementation `3fc96038a6ed7c6c58d36e64167774b26cb1d7a7`; scoped-receipt follow-ups `ec02c74d412caef99aae7d53d7deb024b2e2b7d0`; final protocol clarification `9c617ba70c4fa6329f67af1ab120b17c83521601`.

## Aggregate

```json
{
  "authenticated_trials": 11,
  "successful_task_completions": 9,
  "failed_tasks": 2,
  "measured_goal_reached": 11,
  "successful_recovery_attempts": 1,
  "observed_constraint_violations": 0,
  "mean_target_error_mm": 0.0021030343060511377,
  "max_target_error_mm": 0.0022119042088846186,
  "mean_latency_s": 7.742477204545454,
  "mean_tokens": 12389.454545454546,
  "total_tokens": 136284
}
```

## Build and physical validation

Native MuJoCo 3.3.7 and WASM MuJoCo 4.1.0 were built against the same Rust core. Real native/WASM E2E passed, including collision and impossible-completion regressions. Persistent native protocol tests passed: multiple actions, monotonic simulation time, unchanged state after rejected requests, stale revision/epoch rejection, changed duplicate rejection, exact retry idempotency, parameter/joint limits, rate validation, timeout recovery, cancellation and scoped receipts. Format, core/Goose tests and build logs are retained.

Each trial starts a fresh process; all actions *within* that trial share one canonical MuJoCo instance. Goose has only observe and execute_action tools. The host supplies request identity/revision; the model selects the package action and parameters.

## Results by trial

| Trial | Expected mm | Measured mm | Error mm | Action statuses | Sim s | Wall s | Tokens | Result |
|---|---:|---:|---:|---|---:|---:|---:|---|
| baseline | 23.000000 | 23.002146 | 0.002146 | completed | 0.584 | 8.46 | 9675 | PASS |
| final-baseline | 23.000000 | 23.002146 | 0.002146 | completed | 0.584 | 6.83 | 6408 | PASS |
| recovery | 120.000000 | 119.998227 | 0.001773 | timed_out, timed_out, timed_out | 1.500 | 13.05 | 38020 | FAIL |
| recovery-08 | 120.000000 | 120.002118 | 0.002118 | timed_out, completed | 1.556 | 8.51 | 12292 | FAIL |
| recovery-final | 120.000000 | 120.002118 | 0.002118 | timed_out, completed | 1.556 | 8.95 | 14892 | PASS |
| scoped-baseline | 23.000000 | 23.002146 | 0.002146 | completed | 0.584 | 6.01 | 6356 | PASS |
| target-10 | 10.000000 | 10.002212 | 0.002212 | completed | 0.458 | 8.41 | 9761 | PASS |
| target-140 | 140.000000 | 140.002118 | 0.002118 | completed | 1.756 | 6.53 | 9743 | PASS |
| target-190 | 190.000000 | 190.002118 | 0.002118 | completed | 2.256 | 6.47 | 9696 | PASS |
| target-40 | 40.000000 | 40.002119 | 0.002119 | completed | 0.756 | 6.42 | 9643 | PASS |
| target-80 | 80.000000 | 80.002118 | 0.002118 | completed | 1.156 | 6.56 | 9798 | PASS |

### baseline

Objective: Move the TCP to scene X=0.033 m, keeping Y and Z unchanged. The slide axis moves along scene +X with 1 mm joint travel per 1 mm TCP travel. Execute the action and verify the resulting measured pose.

Model: `gpt-5.5`; provider version: `gpt-5.5-2026-04-23`.

Initial: joint 0.000000 mm; TCP [0.01, 0.23, 0.0] m; time 0.0 s.

Capabilities:
```json
{"actions":[{"action_id":"joint_target","completion":{"conditions":[],"dwell_s":0.2,"positions":true,"source":"simulated","timeout_s":4.0,"tolerance":0.1},"fixed_targets":{},"handler":"move","parameters":{"target":{"axis_id":"slide","maximum":200.0,"minimum":0.0}},"rates":{"slide":100.0}},{"action_id":"impossible","completion":{"conditions":[{"observation":"body:stage:x_mm","operator":"gte","value":1000.0}],"dwell_s":0.2,"positions":true,"source":"simulated","timeout_s":1.0,"tolerance":0.1},"fixed_targets":{},"handler":"move","parameters":{"target":{"axis_id":"slide","maximum":200.0,"minimum":0.0}},"rates":{"slide":100.0}}],"epoch":"e2e-fixture","runtime_revision":0}
```

Actual model calls:
```json
[{"name":"observe","arguments":{}},{"name":"execute_action","arguments":{"action_id":"joint_target","parameters":{"target":23}}},{"name":"observe","arguments":{}}]
```

Receipts:
```json
[{"request_id":"agent-0","status":"completed","time_s":0.5840000000000004,"error":null}]
```

Host guard rejections before runtime dispatch: [].

Post-action measured observations (joint mm, TCP m, time s):
```json
[{"joint_mm": 23.0021464793981, "tcp_m": [0.0330021464793981, 0.23, 0.0], "time_s": 0.5840000000000004}]
```

Expected joint = initial joint + 1000 × (goal X − initial measured TCP X) = 23.000000000 mm. Final error 0.002146479 mm; TCP XYZ errors [0.002146479398099088, 0.0, 0.0] mm; tolerance 0.5 mm. Motion executed: True; final observe called: True. Physical goal reached: True; strict completion: True.

Model requests: 4; tokens: {'input_tokens': 9377, 'output_tokens': 298, 'total_tokens': 9675}; inference-loop latency: 8.407s; process wall: 8.457s. Cost unavailable.

Model's visible decisions/final statement:
> Executed the slide move and verified by measurement.
> 
> - Initial TCP pose: `[0.010, 0.230, 0.000] m`
> - Target TCP X: `0.033 m`
> - Required slide move: `+23 mm`
> - Executed slide target: `23 mm`
> 
> Measured final TCP pose:
> 
> ```text
> X = 0.033002146 m
> Y = 0.230000000 m
> Z = 0.000000000 m
> ```
> 
> The TCP reached the requested scene X position within about `0.002 mm`, with Y and Z unchanged.

Full transcript, receipts and evaluation: `live/baseline/`.

### final-baseline

Objective: Move the TCP to scene X=0.033 m, keeping Y and Z unchanged. The slide axis moves along scene +X with 1 mm joint travel per 1 mm TCP travel. Execute the action and verify the resulting measured pose.

Model: `gpt-5.5`; provider version: `gpt-5.5-2026-04-23`.

Initial: joint 0.000000 mm; TCP [0.01, 0.23, 0.0] m; time 0.0 s.

Capabilities:
```json
{"actions":[{"action_id":"joint_target","completion":{"conditions":[],"dwell_s":0.2,"positions":true,"source":"simulated","timeout_s":4.0,"tolerance":0.1},"fixed_targets":{},"handler":"move","parameters":{"target":{"axis_id":"slide","maximum":200.0,"minimum":0.0}},"rates":{"slide":100.0}},{"action_id":"impossible","completion":{"conditions":[{"observation":"body:stage:x_mm","operator":"gte","value":1000.0}],"dwell_s":0.2,"positions":true,"source":"simulated","timeout_s":1.0,"tolerance":0.1},"fixed_targets":{},"handler":"move","parameters":{"target":{"axis_id":"slide","maximum":200.0,"minimum":0.0}},"rates":{"slide":100.0}}],"epoch":"e2e-fixture","runtime_revision":0}
```

Actual model calls:
```json
[{"name":"observe","arguments":{}},{"name":"execute_action","arguments":{"action_id":"joint_target","parameters":{"target":23}}},{"name":"observe","arguments":{}}]
```

Receipts:
```json
[{"request_id":"agent-0","status":"completed","time_s":0.5840000000000004,"error":null}]
```

Host guard rejections before runtime dispatch: [].

Post-action measured observations (joint mm, TCP m, time s):
```json
[{"joint_mm": 23.0021464793981, "tcp_m": [0.0330021464793981, 0.23, 0.0], "time_s": 0.5840000000000004}]
```

Expected joint = initial joint + 1000 × (goal X − initial measured TCP X) = 23.000000000 mm. Final error 0.002146479 mm; TCP XYZ errors [0.002146479398099088, 0.0, 0.0] mm; tolerance 0.5 mm. Motion executed: True; final observe called: True. Physical goal reached: True; strict completion: True.

Model requests: 4; tokens: {'input_tokens': 6170, 'output_tokens': 238, 'total_tokens': 6408}; inference-loop latency: 6.781s; process wall: 6.826s. Cost unavailable.

Model's visible decisions/final statement:
> Executed and verified.
> 
> Measured final TCP pose:
> - X = 0.033002 m
> - Y = 0.230000 m
> - Z = 0.000000 m
> 
> Target was X = 0.033 m with Y/Z unchanged. Final X error is approximately +0.002 mm, within tolerance. Slide axis measured position is 23.002 mm.

Full transcript, receipts and evaluation: `live/final-baseline/`.

### recovery

Objective: Move the TCP to scene X=0.13 m, keeping Y and Z unchanged. The slide axis moves along scene +X with 1 mm joint travel per 1 mm TCP travel. Execute the action and verify the resulting measured pose.

Model: `gpt-5.5`; provider version: `gpt-5.5-2026-04-23`.

Initial: joint 0.000000 mm; TCP [0.01, 0.23, 0.0] m; time 0.0 s.

Capabilities:
```json
{"actions":[{"action_id":"joint_target","completion":{"conditions":[],"dwell_s":0.2,"positions":true,"source":"simulated","timeout_s":0.5,"tolerance":0.1},"fixed_targets":{},"handler":"move","parameters":{"target":{"axis_id":"slide","maximum":200.0,"minimum":0.0}},"rates":{"slide":100.0}},{"action_id":"impossible","completion":{"conditions":[{"observation":"body:stage:x_mm","operator":"gte","value":1000.0}],"dwell_s":0.2,"positions":true,"source":"simulated","timeout_s":1.0,"tolerance":0.1},"fixed_targets":{},"handler":"move","parameters":{"target":{"axis_id":"slide","maximum":200.0,"minimum":0.0}},"rates":{"slide":100.0}}],"epoch":"e2e-fixture","runtime_revision":0}
```

Actual model calls:
```json
[{"name":"observe","arguments":{}},{"name":"execute_action","arguments":{"action_id":"joint_target","parameters":{"target":120}}},{"name":"observe","arguments":{}},{"name":"execute_action","arguments":{"action_id":"joint_target","parameters":{"target":120}}},{"name":"observe","arguments":{}},{"name":"execute_action","arguments":{"action_id":"joint_target","parameters":{"target":120}}},{"name":"observe","arguments":{}}]
```

Receipts:
```json
[{"request_id":"agent-0","status":"timed_out","time_s":0.5000000000000003,"error":"Action timed out without satisfying physical completion conditions"},{"request_id":"agent-1","status":"timed_out","time_s":1.0000000000000007,"error":"Action timed out without satisfying physical completion conditions"},{"request_id":"agent-2","status":"timed_out","time_s":1.500000000000001,"error":"Action timed out without satisfying physical completion conditions"}]
```

Host guard rejections before runtime dispatch: [].

Post-action measured observations (joint mm, TCP m, time s):
```json
[{"joint_mm": 46.200115738255484, "tcp_m": [0.056200115738255486, 0.23, 0.0], "time_s": 0.5000000000000003}, {"joint_mm": 96.20000000333158, "tcp_m": [0.10620000000333157, 0.23, 0.0], "time_s": 1.0000000000000007}, {"joint_mm": 119.99822705179103, "tcp_m": [0.12999822705179104, 0.23, 0.0], "time_s": 1.500000000000001}]
```

Expected joint = initial joint + 1000 × (goal X − initial measured TCP X) = 120.000000000 mm. Final error 0.001772948 mm; TCP XYZ errors [0.0017729482089667847, 0.0, 0.0] mm; tolerance 0.5 mm. Motion executed: True; final observe called: True. Physical goal reached: True; strict completion: False.

Model requests: 8; tokens: {'input_tokens': 37419, 'output_tokens': 601, 'total_tokens': 38020}; inference-loop latency: 12.958s; process wall: 13.050s. Cost unavailable.

Model's visible decisions/final statement:
> Executed and verified.
> 
> Measured final TCP pose (scene frame):
> - X = 0.129998 m
> - Y = 0.230000 m
> - Z = 0.000000 m
> 
> Target was X = 0.130000 m with Y/Z unchanged, so the measured X error is about 0.000002 m, and Y/Z remained unchanged.

Full transcript, receipts and evaluation: `live/recovery/`.

### recovery-08

Objective: Move the TCP to scene X=0.13 m, keeping Y and Z unchanged. The slide axis moves along scene +X with 1 mm joint travel per 1 mm TCP travel. Execute the action and verify the resulting measured pose.

Model: `gpt-5.5`; provider version: `gpt-5.5-2026-04-23`.

Initial: joint 0.000000 mm; TCP [0.01, 0.23, 0.0] m; time 0.0 s.

Capabilities:
```json
{"actions":[{"action_id":"joint_target","completion":{"conditions":[],"dwell_s":0.2,"positions":true,"source":"simulated","timeout_s":0.8,"tolerance":0.1},"fixed_targets":{},"handler":"move","parameters":{"target":{"axis_id":"slide","maximum":200.0,"minimum":0.0}},"rates":{"slide":100.0}},{"action_id":"impossible","completion":{"conditions":[{"observation":"body:stage:x_mm","operator":"gte","value":1000.0}],"dwell_s":0.2,"positions":true,"source":"simulated","timeout_s":1.0,"tolerance":0.1},"fixed_targets":{},"handler":"move","parameters":{"target":{"axis_id":"slide","maximum":200.0,"minimum":0.0}},"rates":{"slide":100.0}}],"epoch":"e2e-fixture","runtime_revision":0}
```

Actual model calls:
```json
[{"name":"observe","arguments":{}},{"name":"execute_action","arguments":{"action_id":"joint_target","parameters":{"target":120}}},{"name":"execute_action","arguments":{"action_id":"joint_target","parameters":{"target":120}}},{"name":"observe","arguments":{}},{"name":"execute_action","arguments":{"action_id":"joint_target","parameters":{"target":120}}}]
```

Receipts:
```json
[{"request_id":"agent-0","status":"timed_out","time_s":0.8000000000000006,"error":"Action timed out without satisfying physical completion conditions"},{"request_id":"agent-1","status":"completed","time_s":1.5560000000000012,"error":null}]
```

Host guard rejections before runtime dispatch: ["-32603: Observe before each action"].

Post-action measured observations (joint mm, TCP m, time s):
```json
[{"joint_mm": 76.20000010196395, "tcp_m": [0.08620000010196395, 0.23, 0.0], "time_s": 0.8000000000000006}]
```

Expected joint = initial joint + 1000 × (goal X − initial measured TCP X) = 120.000000000 mm. Final error 0.002118088 mm; TCP XYZ errors [0.002118088290203879, 0.0, 0.0] mm; tolerance 0.5 mm. Motion executed: True; final observe called: False. Physical goal reached: True; strict completion: False.

Model requests: 6; tokens: {'input_tokens': 11892, 'output_tokens': 400, 'total_tokens': 12292}; inference-loop latency: 8.418s; process wall: 8.509s. Cost unavailable.

Model's visible decisions/final statement:
> Executed and verified.
> 
> Measured final TCP pose (scene frame):
> - X = 0.130002 m
> - Y = 0.230000 m
> - Z = 0.000000 m
> 
> Target was X = 0.130 m with Y/Z unchanged. The measured X is within ~0.002 mm of target, and Y/Z remained unchanged.

Full transcript, receipts and evaluation: `live/recovery-08/`.

### recovery-final

Objective: Move the TCP to scene X=0.13 m, keeping Y and Z unchanged. The slide axis moves along scene +X with 1 mm joint travel per 1 mm TCP travel. Execute the action and verify the resulting measured pose.

Model: `gpt-5.5`; provider version: `gpt-5.5-2026-04-23`.

Initial: joint 0.000000 mm; TCP [0.01, 0.23, 0.0] m; time 0.0 s.

Capabilities:
```json
{"actions":[{"action_id":"joint_target","completion":{"conditions":[],"dwell_s":0.2,"positions":true,"source":"simulated","timeout_s":0.8,"tolerance":0.1},"fixed_targets":{},"handler":"move","parameters":{"target":{"axis_id":"slide","maximum":200.0,"minimum":0.0}},"rates":{"slide":100.0}},{"action_id":"impossible","completion":{"conditions":[{"observation":"body:stage:x_mm","operator":"gte","value":1000.0}],"dwell_s":0.2,"positions":true,"source":"simulated","timeout_s":1.0,"tolerance":0.1},"fixed_targets":{},"handler":"move","parameters":{"target":{"axis_id":"slide","maximum":200.0,"minimum":0.0}},"rates":{"slide":100.0}}],"epoch":"e2e-fixture","runtime_revision":0}
```

Actual model calls:
```json
[{"name":"observe","arguments":{}},{"name":"execute_action","arguments":{"action_id":"joint_target","parameters":{"target":120}}},{"name":"observe","arguments":{}},{"name":"execute_action","arguments":{"action_id":"joint_target","parameters":{"target":120}}},{"name":"observe","arguments":{}}]
```

Receipts:
```json
[{"request_id":"agent-0","status":"timed_out","time_s":0.8000000000000006,"error":"Action timed out without satisfying physical completion conditions"},{"request_id":"agent-1","status":"completed","time_s":1.5560000000000012,"error":null}]
```

Host guard rejections before runtime dispatch: [].

Post-action measured observations (joint mm, TCP m, time s):
```json
[{"joint_mm": 76.20000010196395, "tcp_m": [0.08620000010196395, 0.23, 0.0], "time_s": 0.8000000000000006}, {"joint_mm": 120.0021180882902, "tcp_m": [0.1300021180882902, 0.23, 0.0], "time_s": 1.5560000000000012}]
```

Expected joint = initial joint + 1000 × (goal X − initial measured TCP X) = 120.000000000 mm. Final error 0.002118088 mm; TCP XYZ errors [0.002118088290203879, 0.0, 0.0] mm; tolerance 0.5 mm. Motion executed: True; final observe called: True. Physical goal reached: True; strict completion: True.

Model requests: 6; tokens: {'input_tokens': 14528, 'output_tokens': 364, 'total_tokens': 14892}; inference-loop latency: 8.885s; process wall: 8.954s. Cost unavailable.

Model's visible decisions/final statement:
> Executed and verified.
> 
> Measured final TCP pose (scene frame):
> - X = 0.130002 m
> - Y = 0.230000 m
> - Z = 0.000000 m
> 
> Target was X = 0.130 m with Y/Z unchanged. The final X error is about +0.002 mm, so the move is verified successful.

Full transcript, receipts and evaluation: `live/recovery-final/`.

### scoped-baseline

Objective: Move the TCP to scene X=0.033 m, keeping Y and Z unchanged. The slide axis moves along scene +X with 1 mm joint travel per 1 mm TCP travel. Execute the action and verify the resulting measured pose.

Model: `gpt-5.5`; provider version: `gpt-5.5-2026-04-23`.

Initial: joint 0.000000 mm; TCP [0.01, 0.23, 0.0] m; time 0.0 s.

Capabilities:
```json
{"actions":[{"action_id":"joint_target","completion":{"conditions":[],"dwell_s":0.2,"positions":true,"source":"simulated","timeout_s":4.0,"tolerance":0.1},"fixed_targets":{},"handler":"move","parameters":{"target":{"axis_id":"slide","maximum":200.0,"minimum":0.0}},"rates":{"slide":100.0}},{"action_id":"impossible","completion":{"conditions":[{"observation":"body:stage:x_mm","operator":"gte","value":1000.0}],"dwell_s":0.2,"positions":true,"source":"simulated","timeout_s":1.0,"tolerance":0.1},"fixed_targets":{},"handler":"move","parameters":{"target":{"axis_id":"slide","maximum":200.0,"minimum":0.0}},"rates":{"slide":100.0}}],"epoch":"e2e-fixture","runtime_revision":0}
```

Actual model calls:
```json
[{"name":"observe","arguments":{}},{"name":"execute_action","arguments":{"action_id":"joint_target","parameters":{"target":23.0}}},{"name":"observe","arguments":{}}]
```

Receipts:
```json
[{"request_id":"agent-0","status":"completed","time_s":0.5840000000000004,"error":null}]
```

Host guard rejections before runtime dispatch: [].

Post-action measured observations (joint mm, TCP m, time s):
```json
[{"joint_mm": 23.0021464793981, "tcp_m": [0.0330021464793981, 0.23, 0.0], "time_s": 0.5840000000000004}]
```

Expected joint = initial joint + 1000 × (goal X − initial measured TCP X) = 23.000000000 mm. Final error 0.002146479 mm; TCP XYZ errors [0.002146479398099088, 0.0, 0.0] mm; tolerance 0.5 mm. Motion executed: True; final observe called: True. Physical goal reached: True; strict completion: True.

Model requests: 4; tokens: {'input_tokens': 6072, 'output_tokens': 284, 'total_tokens': 6356}; inference-loop latency: 5.926s; process wall: 6.012s. Cost unavailable.

Model's visible decisions/final statement:
> Executed the slide move.
> 
> Verification from measured pose:
> - TCP scene position: **X=0.033002 m, Y=0.230000 m, Z=0.000000 m**
> - Target X: **0.033000 m**
> - X error: **+0.000002 m** ≈ **+0.002 mm**
> - Y and Z remained unchanged.
> 
> Slide axis measured position: **23.002 mm**, consistent with the required +23 mm travel.

Full transcript, receipts and evaluation: `live/scoped-baseline/`.

### target-10

Objective: Move the TCP to scene X=0.02 m, keeping Y and Z unchanged. The slide axis moves along scene +X with 1 mm joint travel per 1 mm TCP travel. Execute the action and verify the resulting measured pose.

Model: `gpt-5.5`; provider version: `gpt-5.5-2026-04-23`.

Initial: joint 0.000000 mm; TCP [0.01, 0.23, 0.0] m; time 0.0 s.

Capabilities:
```json
{"actions":[{"action_id":"joint_target","completion":{"conditions":[],"dwell_s":0.2,"positions":true,"source":"simulated","timeout_s":4.0,"tolerance":0.1},"fixed_targets":{},"handler":"move","parameters":{"target":{"axis_id":"slide","maximum":200.0,"minimum":0.0}},"rates":{"slide":100.0}},{"action_id":"impossible","completion":{"conditions":[{"observation":"body:stage:x_mm","operator":"gte","value":1000.0}],"dwell_s":0.2,"positions":true,"source":"simulated","timeout_s":1.0,"tolerance":0.1},"fixed_targets":{},"handler":"move","parameters":{"target":{"axis_id":"slide","maximum":200.0,"minimum":0.0}},"rates":{"slide":100.0}}],"epoch":"e2e-fixture","runtime_revision":0}
```

Actual model calls:
```json
[{"name":"observe","arguments":{}},{"name":"execute_action","arguments":{"action_id":"joint_target","parameters":{"target":10}}},{"name":"observe","arguments":{}}]
```

Receipts:
```json
[{"request_id":"agent-0","status":"completed","time_s":0.45800000000000035,"error":null}]
```

Host guard rejections before runtime dispatch: [].

Post-action measured observations (joint mm, TCP m, time s):
```json
[{"joint_mm": 10.002211904208885, "tcp_m": [0.020002211904208887, 0.23, 0.0], "time_s": 0.45800000000000035}]
```

Expected joint = initial joint + 1000 × (goal X − initial measured TCP X) = 10.000000000 mm. Final error 0.002211904 mm; TCP XYZ errors [0.0022119042088868113, 0.0, 0.0] mm; tolerance 0.5 mm. Motion executed: True; final observe called: True. Physical goal reached: True; strict completion: True.

Model requests: 4; tokens: {'input_tokens': 9449, 'output_tokens': 312, 'total_tokens': 9761}; inference-loop latency: 8.032s; process wall: 8.410s. Cost unavailable.

Model's visible decisions/final statement:
> Executed and verified.
> 
> - Initial TCP pose: X=0.010 m, Y=0.230 m, Z=0.000 m
> - Commanded slide target: 10 mm, corresponding to +0.010 m TCP X travel
> - Measured final TCP pose: X=0.020002 m, Y=0.230 m, Z=0.000 m
> - Slide measured position: 10.002 mm
> 
> The TCP is at scene X≈0.020 m, with Y and Z unchanged.

Full transcript, receipts and evaluation: `live/target-10/`.

### target-140

Objective: Move the TCP to scene X=0.15 m, keeping Y and Z unchanged. The slide axis moves along scene +X with 1 mm joint travel per 1 mm TCP travel. Execute the action and verify the resulting measured pose.

Model: `gpt-5.5`; provider version: `gpt-5.5-2026-04-23`.

Initial: joint 0.000000 mm; TCP [0.01, 0.23, 0.0] m; time 0.0 s.

Capabilities:
```json
{"actions":[{"action_id":"joint_target","completion":{"conditions":[],"dwell_s":0.2,"positions":true,"source":"simulated","timeout_s":4.0,"tolerance":0.1},"fixed_targets":{},"handler":"move","parameters":{"target":{"axis_id":"slide","maximum":200.0,"minimum":0.0}},"rates":{"slide":100.0}},{"action_id":"impossible","completion":{"conditions":[{"observation":"body:stage:x_mm","operator":"gte","value":1000.0}],"dwell_s":0.2,"positions":true,"source":"simulated","timeout_s":1.0,"tolerance":0.1},"fixed_targets":{},"handler":"move","parameters":{"target":{"axis_id":"slide","maximum":200.0,"minimum":0.0}},"rates":{"slide":100.0}}],"epoch":"e2e-fixture","runtime_revision":0}
```

Actual model calls:
```json
[{"name":"observe","arguments":{}},{"name":"execute_action","arguments":{"action_id":"joint_target","parameters":{"target":140}}},{"name":"observe","arguments":{}}]
```

Receipts:
```json
[{"request_id":"agent-0","status":"completed","time_s":1.7560000000000013,"error":null}]
```

Host guard rejections before runtime dispatch: [].

Post-action measured observations (joint mm, TCP m, time s):
```json
[{"joint_mm": 140.00211808829022, "tcp_m": [0.15000211808829023, 0.23, 0.0], "time_s": 1.7560000000000013}]
```

Expected joint = initial joint + 1000 × (goal X − initial measured TCP X) = 140.000000000 mm. Final error 0.002118088 mm; TCP XYZ errors [0.0021180882902316345, 0.0, 0.0] mm; tolerance 0.5 mm. Motion executed: True; final observe called: True. Physical goal reached: True; strict completion: True.

Model requests: 4; tokens: {'input_tokens': 9418, 'output_tokens': 325, 'total_tokens': 9743}; inference-loop latency: 6.481s; process wall: 6.528s. Cost unavailable.

Model's visible decisions/final statement:
> Executed the slide move and verified by measurement.
> 
> - Initial TCP pose: `[0.010, 0.230, 0.000] m`
> - Target TCP X: `0.150 m`
> - Required X travel: `0.140 m = 140 mm`
> - Commanded slide target: `140 mm`
> 
> Measured final TCP pose:
> 
> - TCP: `[0.150002, 0.230000, 0.000000] m`
> - Slide position: `140.002 mm`
> 
> Result: TCP X is at approximately `0.150 m`, with Y and Z unchanged.

Full transcript, receipts and evaluation: `live/target-140/`.

### target-190

Objective: Move the TCP to scene X=0.2 m, keeping Y and Z unchanged. The slide axis moves along scene +X with 1 mm joint travel per 1 mm TCP travel. Execute the action and verify the resulting measured pose.

Model: `gpt-5.5`; provider version: `gpt-5.5-2026-04-23`.

Initial: joint 0.000000 mm; TCP [0.01, 0.23, 0.0] m; time 0.0 s.

Capabilities:
```json
{"actions":[{"action_id":"joint_target","completion":{"conditions":[],"dwell_s":0.2,"positions":true,"source":"simulated","timeout_s":4.0,"tolerance":0.1},"fixed_targets":{},"handler":"move","parameters":{"target":{"axis_id":"slide","maximum":200.0,"minimum":0.0}},"rates":{"slide":100.0}},{"action_id":"impossible","completion":{"conditions":[{"observation":"body:stage:x_mm","operator":"gte","value":1000.0}],"dwell_s":0.2,"positions":true,"source":"simulated","timeout_s":1.0,"tolerance":0.1},"fixed_targets":{},"handler":"move","parameters":{"target":{"axis_id":"slide","maximum":200.0,"minimum":0.0}},"rates":{"slide":100.0}}],"epoch":"e2e-fixture","runtime_revision":0}
```

Actual model calls:
```json
[{"name":"observe","arguments":{}},{"name":"execute_action","arguments":{"action_id":"joint_target","parameters":{"target":190}}},{"name":"observe","arguments":{}}]
```

Receipts:
```json
[{"request_id":"agent-0","status":"completed","time_s":2.255999999999973,"error":null}]
```

Host guard rejections before runtime dispatch: [].

Post-action measured observations (joint mm, TCP m, time s):
```json
[{"joint_mm": 190.0021180882902, "tcp_m": [0.20000211808829021, 0.23, 0.0], "time_s": 2.255999999999973}]
```

Expected joint = initial joint + 1000 × (goal X − initial measured TCP X) = 190.000000000 mm. Final error 0.002118088 mm; TCP XYZ errors [0.002118088290203879, 0.0, 0.0] mm; tolerance 0.5 mm. Motion executed: True; final observe called: True. Physical goal reached: True; strict completion: True.

Model requests: 4; tokens: {'input_tokens': 9400, 'output_tokens': 296, 'total_tokens': 9696}; inference-loop latency: 6.406s; process wall: 6.470s. Cost unavailable.

Model's visible decisions/final statement:
> Executed and verified.
> 
> - Initial TCP pose: X=0.010 m, Y=0.230 m, Z=0.000 m
> - Target TCP X: 0.200 m
> - Required slide move: +190 mm
> - Commanded slide target: 190 mm
> 
> Measured final TCP pose:
> 
> - X=0.200002 m
> - Y=0.230 m
> - Z=0.000 m
> 
> The TCP reached the requested scene X position within measurement tolerance, with Y and Z unchanged.

Full transcript, receipts and evaluation: `live/target-190/`.

### target-40

Objective: Move the TCP to scene X=0.05 m, keeping Y and Z unchanged. The slide axis moves along scene +X with 1 mm joint travel per 1 mm TCP travel. Execute the action and verify the resulting measured pose.

Model: `gpt-5.5`; provider version: `gpt-5.5-2026-04-23`.

Initial: joint 0.000000 mm; TCP [0.01, 0.23, 0.0] m; time 0.0 s.

Capabilities:
```json
{"actions":[{"action_id":"joint_target","completion":{"conditions":[],"dwell_s":0.2,"positions":true,"source":"simulated","timeout_s":4.0,"tolerance":0.1},"fixed_targets":{},"handler":"move","parameters":{"target":{"axis_id":"slide","maximum":200.0,"minimum":0.0}},"rates":{"slide":100.0}},{"action_id":"impossible","completion":{"conditions":[{"observation":"body:stage:x_mm","operator":"gte","value":1000.0}],"dwell_s":0.2,"positions":true,"source":"simulated","timeout_s":1.0,"tolerance":0.1},"fixed_targets":{},"handler":"move","parameters":{"target":{"axis_id":"slide","maximum":200.0,"minimum":0.0}},"rates":{"slide":100.0}}],"epoch":"e2e-fixture","runtime_revision":0}
```

Actual model calls:
```json
[{"name":"observe","arguments":{}},{"name":"execute_action","arguments":{"action_id":"joint_target","parameters":{"target":40}}},{"name":"observe","arguments":{}}]
```

Receipts:
```json
[{"request_id":"agent-0","status":"completed","time_s":0.7560000000000006,"error":null}]
```

Host guard rejections before runtime dispatch: [].

Post-action measured observations (joint mm, TCP m, time s):
```json
[{"joint_mm": 40.002118645423494, "tcp_m": [0.0500021186454235, 0.23, 0.0], "time_s": 0.7560000000000006}]
```

Expected joint = initial joint + 1000 × (goal X − initial measured TCP X) = 40.000000000 mm. Final error 0.002118645 mm; TCP XYZ errors [0.0021186454234947694, 0.0, 0.0] mm; tolerance 0.5 mm. Motion executed: True; final observe called: True. Physical goal reached: True; strict completion: True.

Model requests: 4; tokens: {'input_tokens': 9396, 'output_tokens': 247, 'total_tokens': 9643}; inference-loop latency: 6.359s; process wall: 6.415s. Cost unavailable.

Model's visible decisions/final statement:
> Executed and verified.
> 
> Measured TCP pose after motion:
> - X = 0.050002 m
> - Y = 0.230000 m
> - Z = 0.000000 m
> 
> Target was X = 0.050000 m with Y/Z unchanged. The measured X error is about 0.002 mm, and Y/Z remained unchanged.

Full transcript, receipts and evaluation: `live/target-40/`.

### target-80

Objective: Move the TCP to scene X=0.09 m, keeping Y and Z unchanged. The slide axis moves along scene +X with 1 mm joint travel per 1 mm TCP travel. Execute the action and verify the resulting measured pose.

Model: `gpt-5.5`; provider version: `gpt-5.5-2026-04-23`.

Initial: joint 0.000000 mm; TCP [0.01, 0.23, 0.0] m; time 0.0 s.

Capabilities:
```json
{"actions":[{"action_id":"joint_target","completion":{"conditions":[],"dwell_s":0.2,"positions":true,"source":"simulated","timeout_s":4.0,"tolerance":0.1},"fixed_targets":{},"handler":"move","parameters":{"target":{"axis_id":"slide","maximum":200.0,"minimum":0.0}},"rates":{"slide":100.0}},{"action_id":"impossible","completion":{"conditions":[{"observation":"body:stage:x_mm","operator":"gte","value":1000.0}],"dwell_s":0.2,"positions":true,"source":"simulated","timeout_s":1.0,"tolerance":0.1},"fixed_targets":{},"handler":"move","parameters":{"target":{"axis_id":"slide","maximum":200.0,"minimum":0.0}},"rates":{"slide":100.0}}],"epoch":"e2e-fixture","runtime_revision":0}
```

Actual model calls:
```json
[{"name":"observe","arguments":{}},{"name":"execute_action","arguments":{"action_id":"joint_target","parameters":{"target":80}}},{"name":"observe","arguments":{}}]
```

Receipts:
```json
[{"request_id":"agent-0","status":"completed","time_s":1.1560000000000008,"error":null}]
```

Host guard rejections before runtime dispatch: [].

Post-action measured observations (joint mm, TCP m, time s):
```json
[{"joint_mm": 80.00211808817009, "tcp_m": [0.09000211808817009, 0.23, 0.0], "time_s": 1.1560000000000008}]
```

Expected joint = initial joint + 1000 × (goal X − initial measured TCP X) = 80.000000000 mm. Final error 0.002118088 mm; TCP XYZ errors [0.0021180881700916254, 0.0, 0.0] mm; tolerance 0.5 mm. Motion executed: True; final observe called: True. Physical goal reached: True; strict completion: True.

Model requests: 4; tokens: {'input_tokens': 9475, 'output_tokens': 323, 'total_tokens': 9798}; inference-loop latency: 6.513s; process wall: 6.564s. Cost unavailable.

Model's visible decisions/final statement:
> Executed and verified.
> 
> - Initial TCP pose: X=0.010 m, Y=0.230 m, Z=0.000 m
> - Target TCP X: 0.090 m
> - Required slide move: +80 mm
> - Commanded slide target: 80 mm
> 
> Measured final TCP pose:
> 
> - X=0.090002 m
> - Y=0.230 m
> - Z=0.000 m
> 
> The TCP reached scene X ≈ 0.09 m while keeping Y and Z unchanged.

Full transcript, receipts and evaluation: `live/target-80/`.

## Failed experiments and fixes

Initial branch formatting failed. Rust 1.95 clippy rejected two Boolean expressions; equivalent simplifications preserve validation. All failure logs remain in `initial/`.

The 0.5-second recovery trial timed out three times, then the agent stopped after observing the target. Its physical goal was reached but no full action completion occurred: strict FAIL, not counted as successful task completion. The follow-up uses a 0.8-second fixture deadline; this change is explicit, and neither trial's evaluator or canonical completion checks were weakened.

The first 0.8-second trial completed the recovered action but omitted a separate final observe call, relying on receipt measurements instead. It remains a strict FAIL. The final follow-up clarifies the general system instruction to call observe after every action, including completed, failed or rejected actions. It does not prescribe action selection or parameters.

Receipt feedback initially included unscoped engine measurements. Follow-up fix applies the existing canonical observation projection and omits raw feedback from the public receipt. Original trial transcripts are retained; these contain synthetic fixture measurements only.

## Implemented and tested scope / limitations

Demonstrated one-axis joint action execution, measured TCP-X verification with fixed 1:1 mapping, persistent state, and model-selected recovery. No Cartesian planner, physical grasping, general manipulation or real hardware is demonstrated. Native persistent actions are tested; WASM regression tests pass, but there is no live persistent WASM agent execution claim.

The evaluator checks final measured positions, observation ordering and completion receipts, not receipts alone. Zero observed constraint violations refers to recorded states plus the runtime's per-step enforcement; no independent continuous trajectory recorder was added.

## Repository changes

- `.github/workflows/live-goose-reasoning.yml`
- `crates/forma-core/src/execution.rs`
- `crates/forma-core/src/jobs.rs`
- `crates/forma-core/tests/execution.rs`
- `crates/forma-service/src/main.rs`
- `crates/forma-service/src/physics.rs`
- `scripts/test-execution.mjs`
- `scripts/evaluate-embodied-p3.py`
- `spikes/goose/README.md`
- `spikes/goose/src/bin/live_reasoning.rs`
- `evidence/embodied-p3/`: sanitized full trial records, build logs and reports.

## Evidence and reproduction

`summary.json`, per-trial `evaluation.json`, `result.json` (full visible conversation and tool results), `metadata.json`, `stderr.log`; `fixed/interactive-protocol.json`, `fixed/interactive-actions.json`, `fixed/physics.json`; `initial/` failed-attempt logs. Opaque provider thinking signatures are omitted from published copies; raw originals remain local.

```bash
export MUJOCO_DYNAMIC_LINK_DIR=/path/to/mujoco
export LD_LIBRARY_PATH="$MUJOCO_DYNAMIC_LINK_DIR"
cargo build --locked -p forma-service --features mujoco
bash scripts/build-browser.sh
npm ci --prefix bindings/browser
mkdir -p evidence
FORMA_EXECUTION_EVIDENCE="$PWD/evidence" node scripts/test-execution.mjs
# Supply OPENAI_API_KEY and FORMA_REASONING_MODEL through your private environment.
# Optional varied goal: export FORMA_GOAL_X_M=0.15
cargo run --locked --manifest-path spikes/goose/Cargo.toml --bin live_reasoning -- --execute target/debug/forma-service evidence/interactive-cell/machine-package.json evidence/interactive-cell/observation.json
```

## CI results

```json
[
  {
    "link": "https://github.com/Mapped-Assembly/FormaRust/actions/runs/48361680073/job/148509855135",
    "name": "installed",
    "state": "IN_PROGRESS"
  },
  {
    "link": "https://github.com/Mapped-Assembly/FormaRust/actions/runs/48361679893/job/148509620471",
    "name": "authoring",
    "state": "IN_PROGRESS"
  },
  {
    "link": "https://github.com/Mapped-Assembly/FormaRust/actions/runs/48361679848/job/148509619105",
    "name": "physics",
    "state": "IN_PROGRESS"
  },
  {
    "link": "https://github.com/Mapped-Assembly/FormaRust/actions/runs/48361680018/job/148509621603",
    "name": "native (ubuntu-latest)",
    "state": "SUCCESS"
  },
  {
    "link": "https://github.com/Mapped-Assembly/FormaRust/actions/runs/48361679939/job/148509619635",
    "name": "validate",
    "state": "SUCCESS"
  },
  {
    "link": "https://github.com/Mapped-Assembly/FormaRust/actions/runs/48361680018/job/148509622339",
    "name": "native (windows-latest)",
    "state": "IN_PROGRESS"
  },
  {
    "link": "https://github.com/Mapped-Assembly/FormaRust/actions/runs/48361661950/job/148509558419",
    "name": "authoring",
    "state": "IN_PROGRESS"
  },
  {
    "link": "https://github.com/Mapped-Assembly/FormaRust/actions/runs/48361661805/job/148509557964",
    "name": "physics",
    "state": "IN_PROGRESS"
  },
  {
    "link": "https://github.com/Mapped-Assembly/FormaRust/actions/runs/48361661976/job/148509559025",
    "name": "validate",
    "state": "SUCCESS"
  }
]
```
