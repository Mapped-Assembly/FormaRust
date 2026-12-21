# P4 — autonomous SO-101 manipulation validation

Tested-source CI: native Goose on **Linux and Windows**, workspace validation and physics workflows passed at `aa36704d341fef722eee88d428a36b620a1a2ea9`. [CI snapshot](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/ci-tested-source.json).

The final committed-build success lifted the cube **50.52 mm**, retained it for **2.624 s**, released it and established **3.418 s** settling. Final horizontal placement error was **1.881 mm**. Its **23 native commands** replayed successfully. A separate committed-build attempt correctly stopped on the penetration guard; that failed physical outcome also replayed.

Tested implementation: `aa36704d341fef722eee88d428a36b620a1a2ea9`. PR #58 remains **draft**, targeting `dev`.

Evaluator/replay/report revision: `dfe9fcc5f1c4b7c26c5847fb6a9286f09923f59b`. No runtime changes after the tested implementation.

## Result

**4/5 independently verified autonomous placement trials**, plus 3 intentional cancellation controls; **7 successful no-inference replays**. All attempts, including cancellation failures, are retained below. The agent independently selected multi-joint moves, grasp positions and gripper actions from live measurements; no reference controller, movement sequence, coordinates or evaluator goal contract was provided to it.

## Implementation and validation

Native runtime and Goose compiled. Workspace tests/clippy, MuJoCo-feature clippy, native/WASM execution regressions, Goose tests/clippy and adversarial evidence checks passed. Real SO-101 and gantry tool integration tests verify rejected waits/actions, required re-observation, stale identity rejection and successful recovery. Unit tests cover tool/mutation/request/token budgets and terminal transport failures. Logs: [checks](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/checks).

Corrections: formatting; terminal budget enforcement; explicit 4096-token output limit, 80-request limit and reported-token stopping threshold; bounded native reads; no retry after ambiguous transport failure; Ctrl-C registered before native startup; append-only evidence journal; exact replay comparison for integer revisions and comparison of final rejection errors.

The first replay of the guard-fault trial exposed mismatched JSON string quoting in the replay checker. Its failed result is retained as `committed-baseline/replay-before-error-quoting-fix.json`. After matching the native error serialization, all commands and the final rejection replayed identically.

## Every attempted session

| Attempt | Exit | Independent outcome | Replay | Provider responses | Wall seconds |
|---|---:|---|---|---:|---:|
| committed-baseline | 1 | FAIL / not established | PASS | 9 | 26.279 |
| committed-repeat | 0 | PASS | PASS | 20 | 59.800 |
| final-baseline | 0 | PASS | PASS | 23 | 62.264 |
| initial-autonomous | 0 | PASS | PASS | 21 | 61.785 |
| operator-cancellation | -2 | FAIL / not established | not established | unknown | 1.522 |
| operator-cancellation-fixed | 1 | FAIL / not established | PASS | 0 | 1.686 |
| operator-cancellation-inference | 1 | FAIL / not established | PASS | 1 | 8.042 |
| varied-placement | 0 | PASS | PASS | 29 | 82.478 |

### committed-baseline

Objective: **Pick up the orange cube and place it on the green target area.**

Type: autonomous placement. Source: `aa36704d341fef722eee88d428a36b620a1a2ea9`. Fixture: `/tmp/forma57-generic`.

[Full sanitized session](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/committed-baseline/session.json.gz), [metadata](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/committed-baseline/metadata.json), [stderr](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/committed-baseline/stderr.log).

Independent evaluator:
```json
{
  "passed": false,
  "kind": "object_placement",
  "checks": {
    "protocol_completed": false,
    "no_terminal_fault": false,
    "time_advanced": true,
    "completed_action": true,
    "lifted": false,
    "retained": false,
    "released": false,
    "positioned": false,
    "resting_height": true,
    "final_settled": false,
    "settling_dwell": false
  },
  "metrics": {
    "maximum_lift_m": 0.0,
    "retention_s": 0.0,
    "final_settling_s": 0.0,
    "horizontal_error_m": 0.12384770544925164,
    "height_error_m": 0.0010449873699614667
  },
  "observations": 202,
  "failures": [
    "protocol_completed",
    "no_terminal_fault",
    "lifted",
    "retained",
    "released",
    "positioned",
    "final_settled",
    "settling_dwell"
  ],
  "source": "independent_trace_evaluation"
}
```

Deterministic replay:
```json
{
  "passed": true,
  "commands_replayed": 12,
  "provider_calls": 0,
  "comparison": "Full ordered receipts and scoped observations; exact integers, float abs 1e-8 / rel 1e-9"
}
```

Usage: `{"input_tokens": 64011, "output_tokens": 1464, "total_tokens": 65475, "cache_read_input_tokens": 47104}`. Completed provider responses: 9; inference prepares started: 9. Elapsed: 24.376 s. Failure: `Session terminal or inference/tool/time budget exhausted`. Physical guard faults: **1**.

Final state available: `False`. Final observe error: `runtime rejected request: "EXECUTION at runtime: Current physics feedback unavailable after fault"`. When final state is unavailable, the final entry below is only the **last valid recorded sample**, not a claim about the faulted state.

Initial / peak-lift / final (or last-valid) object observations:

**initial**
```json
{"time_s":0.0,"tcp_scene_m":[0.17948789856238756,0.04133750402782843,-0.011797376693026839],"cube":{"angular_speed_rad_s":0.0,"asset_id":"cube-asset","asset_version":null,"body_origin_scene_m":[0.22,0.015,-0.025],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":0.0,"name":"cube","rotation_scene_xyzw":[-0.7071067811865475,0.0,0.0,0.7071067811865476],"source_digest":"8fbb7c03948300e7f097fc7077b85da956864075a4895e9a346cc52e18eaf97d"},"forces":{"cube":[0.0,0.0]},"target":[0.2,0.0005,0.1]}
```

**peak_lift_observation**
```json
{"time_s":0.0,"tcp_scene_m":[0.17948789856238756,0.04133750402782843,-0.011797376693026839],"cube":{"angular_speed_rad_s":0.0,"asset_id":"cube-asset","asset_version":null,"body_origin_scene_m":[0.22,0.015,-0.025],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":0.0,"name":"cube","rotation_scene_xyzw":[-0.7071067811865475,0.0,0.0,0.7071067811865476],"source_digest":"8fbb7c03948300e7f097fc7077b85da956864075a4895e9a346cc52e18eaf97d"},"forces":{"cube":[0.0,0.0]},"target":[0.2,0.0005,0.1]}
```

**final**
```json
{"time_s":4.00999999999978,"tcp_scene_m":[0.22049997144680356,0.03051498052042441,-0.0254536084719624],"cube":{"angular_speed_rad_s":0.6745781117766957,"asset_id":"cube-asset","asset_version":null,"body_origin_scene_m":[0.22016362020357577,0.013955012630038535,-0.022195264087159064],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":0.02041824506323269,"name":"cube","rotation_scene_xyzw":[-0.6593895816621776,0.0010873118903100146,-0.004159676554213146,0.751789128971147],"source_digest":"8fbb7c03948300e7f097fc7077b85da956864075a4895e9a346cc52e18eaf97d"},"forces":{"cube":[4.113924148655587,19.424913286756535]},"target":[0.2,0.0005,0.1]}
```

Actual native commands and physical execution receipts:

| Tool | Agent-derived command/parameters | Receipt/status |
|---|---|---|
| check_reachability | `{"op":"check_reachability","position_scene_m":[0.22,0.041,-0.025],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":null,"receipt":{},"completion":null,"error":null,"measured_error_m":null}` |
| check_reachability | `{"op":"check_reachability","position_scene_m":[0.22,0.025,-0.025],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":null,"receipt":{},"completion":null,"error":null,"measured_error_m":null}` |
| check_reachability | `{"op":"check_reachability","position_scene_m":[0.22,0.03,-0.025],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":null,"receipt":{},"completion":null,"error":null,"measured_error_m":null}` |
| check_reachability | `{"op":"check_reachability","position_scene_m":[0.2,0.06,0.1],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":null,"receipt":{},"completion":null,"error":null,"measured_error_m":null}` |
| move_end_effector | `{"op":"move_end_effector","record_observations":true,"action":{"request_id":"agent-1","epoch":"so101-fixture","expected_revision":0,"action_id":"arm_joints","parameters":{}},"position_scene_m":[0.22,0.05,-0.025],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":"waiting_for_action","receipt":{"action_id":"arm_joints","error":null,"feedback_valid":true,"request_id":"agent-1","runtime_revision":609,"status":"completed","time_s":1.2160000000000009},"completion":{"action_id":"arm_joints","contact_object":null,"dwell_s":0.20000000000000018,"status":"completed","time_s":1.2160000000000009},"error":null,"measured_error_m":0.0003289936072511218}` |
| move_end_effector | `{"op":"move_end_effector","record_observations":true,"action":{"request_id":"agent-2","epoch":"so101-fixture","expected_revision":609,"action_id":"arm_joints","parameters":{}},"position_scene_m":[0.22,0.03,-0.025],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":"waiting_for_action","receipt":{"action_id":"arm_joints","error":null,"feedback_valid":true,"request_id":"agent-2","runtime_revision":897,"status":"completed","time_s":1.7900000000000014},"completion":{"action_id":"arm_joints","contact_object":null,"dwell_s":0.20000000000000018,"status":"completed","time_s":1.7900000000000014},"error":null,"measured_error_m":0.00015082077712192635}` |
| set_gripper | `{"op":"set_gripper","record_observations":true,"action":{"request_id":"agent-3","epoch":"so101-fixture","expected_revision":897,"action_id":"close_gripper","parameters":{"position":-5.0}}}` | `{"status":"faulted","receipt":{"action_id":"close_gripper","error":"EXECUTION at runtime: Physical penetration limit exceeded","feedback_valid":false,"request_id":"agent-3","runtime_revision":2009,"status":"faulted","time_s":4.00999999999978},"completion":null,"error":null,"measured_error_m":null}` |

All tool calls (including reads), results, messages and dense intermediate observations are retained in [session.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/committed-baseline/session.json.gz). The compact [actions.json](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/committed-baseline/actions.json) includes every native mutation/IK command.

Recorded measured state replay (not generated imagery or interpolated trajectories):

![committed-baseline](https://github.com/Mapped-Assembly/FormaRust/raw/refs/heads/feat/embodied-p4-session/evidence/embodied-agent-session/committed-baseline/execution.gif)

### committed-repeat

Objective: **Pick up the orange cube and place it on the green target area.**

Type: autonomous placement. Source: `aa36704d341fef722eee88d428a36b620a1a2ea9`. Fixture: `/tmp/forma57-generic`.

[Full sanitized session](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/committed-repeat/session.json.gz), [metadata](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/committed-repeat/metadata.json), [stderr](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/committed-repeat/stderr.log).

Independent evaluator:
```json
{
  "passed": true,
  "kind": "object_placement",
  "checks": {
    "protocol_completed": true,
    "no_terminal_fault": true,
    "time_advanced": true,
    "completed_action": true,
    "lifted": true,
    "retained": true,
    "released": true,
    "positioned": true,
    "resting_height": true,
    "final_settled": true,
    "settling_dwell": true
  },
  "metrics": {
    "maximum_lift_m": 0.050518538373574465,
    "retention_s": 2.6239999999998727,
    "final_settling_s": 3.4180000000011415,
    "horizontal_error_m": 0.0018810233605199,
    "height_error_m": 6.120156801461656e-05
  },
  "observations": 664,
  "failures": [],
  "source": "independent_trace_evaluation"
}
```

Deterministic replay:
```json
{
  "passed": true,
  "commands_replayed": 23,
  "provider_calls": 0,
  "comparison": "Full ordered receipts and scoped observations; exact integers, float abs 1e-8 / rel 1e-9"
}
```

Usage: `{"input_tokens": 434260, "output_tokens": 2946, "total_tokens": 437206, "cache_read_input_tokens": 356352}`. Completed provider responses: 20; inference prepares started: 20. Elapsed: 57.626 s. Failure: `None`. Physical guard faults: **0**.

Final state available: `True`. Final observe error: `None`. When final state is unavailable, the final entry below is only the **last valid recorded sample**, not a claim about the faulted state.

Initial / peak-lift / final (or last-valid) object observations:

**initial**
```json
{"time_s":0.0,"tcp_scene_m":[0.17948789856238756,0.04133750402782843,-0.011797376693026839],"cube":{"angular_speed_rad_s":0.0,"asset_id":"cube-asset","asset_version":null,"body_origin_scene_m":[0.22,0.015,-0.025],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":0.0,"name":"cube","rotation_scene_xyzw":[-0.7071067811865475,0.0,0.0,0.7071067811865476],"source_digest":"8fbb7c03948300e7f097fc7077b85da956864075a4895e9a346cc52e18eaf97d"},"forces":{"cube":[0.0,0.0]},"target":[0.2,0.0005,0.1]}
```

**peak_lift_observation**
```json
{"time_s":6.019999999999559,"tcp_scene_m":[0.22020653212717203,0.079700279650586,-0.025088186381270788],"cube":{"angular_speed_rad_s":0.05229354160551378,"asset_id":"cube-asset","asset_version":null,"body_origin_scene_m":[0.21973155139678993,0.06551853837357446,-0.019690440468860444],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":0.012329013101400308,"name":"cube","rotation_scene_xyzw":[-0.6771279627838611,-0.01876373199796714,-0.02224172464957205,0.7352897048526513],"source_digest":"8fbb7c03948300e7f097fc7077b85da956864075a4895e9a346cc52e18eaf97d"},"forces":{"cube":[37.966250066251696,37.844769037912016]},"target":[0.2,0.0005,0.1]}
```

**final**
```json
{"time_s":13.184000000001072,"tcp_scene_m":[0.2039031816750319,0.0795829867895546,0.09573566916770733],"cube":{"angular_speed_rad_s":1.08075002734574e-15,"asset_id":"cube-asset","asset_version":null,"body_origin_scene_m":[0.20135832012804541,0.014938798431985385,0.09869876392896282],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":2.45106711126108e-16,"name":"cube","rotation_scene_xyzw":[-0.6636206103737642,-0.24414685229826885,-0.24414685229826885,0.6636206103737643],"source_digest":"8fbb7c03948300e7f097fc7077b85da956864075a4895e9a346cc52e18eaf97d"},"forces":{"cube":[0.0,0.0]},"target":[0.2,0.0005,0.1]}
```

Actual native commands and physical execution receipts:

| Tool | Agent-derived command/parameters | Receipt/status |
|---|---|---|
| check_reachability | `{"op":"check_reachability","position_scene_m":[0.22,0.06,-0.025],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":null,"receipt":{},"completion":null,"error":null,"measured_error_m":null}` |
| check_reachability | `{"op":"check_reachability","position_scene_m":[0.22,0.025,-0.025],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":null,"receipt":{},"completion":null,"error":null,"measured_error_m":null}` |
| check_reachability | `{"op":"check_reachability","position_scene_m":[0.2,0.06,0.1],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":null,"receipt":{},"completion":null,"error":null,"measured_error_m":null}` |
| check_reachability | `{"op":"check_reachability","position_scene_m":[0.2,0.025,0.1],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":null,"receipt":{},"completion":null,"error":null,"measured_error_m":null}` |
| move_end_effector | `{"op":"move_end_effector","record_observations":true,"action":{"request_id":"agent-1","epoch":"so101-fixture","expected_revision":0,"action_id":"arm_joints","parameters":{}},"position_scene_m":[0.22,0.06,-0.025],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":"waiting_for_action","receipt":{"action_id":"arm_joints","error":null,"feedback_valid":true,"request_id":"agent-1","runtime_revision":688,"status":"completed","time_s":1.374000000000001},"completion":{"action_id":"arm_joints","contact_object":null,"dwell_s":0.20000000000000018,"status":"completed","time_s":1.374000000000001},"error":null,"measured_error_m":0.00028511833786352606}` |
| move_end_effector | `{"op":"move_end_effector","record_observations":true,"action":{"request_id":"agent-2","epoch":"so101-fixture","expected_revision":688,"action_id":"arm_joints","parameters":{}},"position_scene_m":[0.22,0.028,-0.025],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":"waiting_for_action","receipt":{"action_id":"arm_joints","error":null,"feedback_valid":true,"request_id":"agent-2","runtime_revision":1088,"status":"completed","time_s":2.1719999999999824},"completion":{"action_id":"arm_joints","contact_object":null,"dwell_s":0.19999999999998086,"status":"completed","time_s":2.1719999999999824},"error":null,"measured_error_m":0.00019300676509334796}` |
| set_gripper | `{"op":"set_gripper","record_observations":true,"action":{"request_id":"agent-3","epoch":"so101-fixture","expected_revision":1088,"action_id":"close_gripper","parameters":{"position":-5.0}}}` | `{"status":"waiting_for_action","receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"agent-3","runtime_revision":2523,"status":"completed","time_s":5.039999999999667},"completion":{"action_id":"close_gripper","contact_object":"task_cube","dwell_s":0.19999999999997797,"status":"completed","time_s":5.039999999999667},"error":null,"measured_error_m":null}` |
| move_end_effector | `{"op":"move_end_effector","record_observations":true,"action":{"request_id":"agent-4","epoch":"so101-fixture","expected_revision":2523,"action_id":"arm_joints","parameters":{}},"position_scene_m":[0.2203,0.08,-0.0251],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":"waiting_for_action","receipt":{"action_id":"arm_joints","error":null,"feedback_valid":true,"request_id":"agent-4","runtime_revision":3108,"status":"completed","time_s":6.207999999999538},"completion":{"action_id":"arm_joints","contact_object":null,"dwell_s":0.19999999999997797,"status":"completed","time_s":6.207999999999538},"error":null,"measured_error_m":0.0005141439565001626}` |
| move_end_effector | `{"op":"move_end_effector","record_observations":true,"action":{"request_id":"agent-5","epoch":"so101-fixture","expected_revision":3108,"action_id":"arm_joints","parameters":{}},"position_scene_m":[0.2005,0.08,0.0946],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":"waiting_for_action","receipt":{"action_id":"arm_joints","error":null,"feedback_valid":true,"request_id":"agent-5","runtime_revision":4057,"status":"completed","time_s":8.103999999999376},"completion":{"action_id":"arm_joints","contact_object":null,"dwell_s":0.20000000000002416,"status":"completed","time_s":8.103999999999376},"error":null,"measured_error_m":0.00026319370728331053}` |
| move_end_effector | `{"op":"move_end_effector","record_observations":true,"action":{"request_id":"agent-6","epoch":"so101-fixture","expected_revision":4057,"action_id":"arm_joints","parameters":{}},"position_scene_m":[0.204,0.031,0.0958],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":"waiting_for_action","receipt":{"action_id":"arm_joints","error":null,"feedback_valid":true,"request_id":"agent-6","runtime_revision":4609,"status":"completed","time_s":9.205999999999744},"completion":{"action_id":"arm_joints","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":9.205999999999744},"error":null,"measured_error_m":0.0004289621469761511}` |
| set_gripper | `{"op":"set_gripper","record_observations":true,"action":{"request_id":"agent-7","epoch":"so101-fixture","expected_revision":4609,"action_id":"open_gripper","parameters":{}}}` | `{"status":"waiting_for_action","receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"agent-7","runtime_revision":6044,"status":"completed","time_s":12.074000000000702},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":12.074000000000702},"error":null,"measured_error_m":null}` |
| move_end_effector | `{"op":"move_end_effector","record_observations":true,"action":{"request_id":"agent-8","epoch":"so101-fixture","expected_revision":6044,"action_id":"arm_joints","parameters":{}},"position_scene_m":[0.204,0.08,0.0958],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":"waiting_for_action","receipt":{"action_id":"arm_joints","error":null,"feedback_valid":true,"request_id":"agent-8","runtime_revision":6600,"status":"completed","time_s":13.184000000001072},"completion":{"action_id":"arm_joints","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":13.184000000001072},"error":null,"measured_error_m":0.0004329113785973699}` |

All tool calls (including reads), results, messages and dense intermediate observations are retained in [session.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/committed-repeat/session.json.gz). The compact [actions.json](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/committed-repeat/actions.json) includes every native mutation/IK command.

Recorded measured state replay (not generated imagery or interpolated trajectories):

![committed-repeat](https://github.com/Mapped-Assembly/FormaRust/raw/refs/heads/feat/embodied-p4-session/evidence/embodied-agent-session/committed-repeat/execution.gif)

### final-baseline

Objective: **Pick up the orange cube and place it on the green target area.**

Type: autonomous placement. Source: `intermediate working tree before early-cancellation fix`. Fixture: `/tmp/forma57-generic`.

[Full sanitized session](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/final-baseline/session.json.gz), [metadata](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/final-baseline/metadata.json), [stderr](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/final-baseline/stderr.log).

Independent evaluator:
```json
{
  "passed": true,
  "kind": "object_placement",
  "checks": {
    "protocol_completed": true,
    "no_terminal_fault": true,
    "time_advanced": true,
    "completed_action": true,
    "lifted": true,
    "retained": true,
    "released": true,
    "positioned": true,
    "resting_height": true,
    "final_settled": true,
    "settling_dwell": true
  },
  "metrics": {
    "maximum_lift_m": 0.04380567602500706,
    "retention_s": 2.3899999999998522,
    "final_settling_s": 3.7780000000012617,
    "horizontal_error_m": 0.0018735953424876568,
    "height_error_m": 6.120156801460962e-05
  },
  "observations": 677,
  "failures": [],
  "source": "independent_trace_evaluation"
}
```

Deterministic replay:
```json
{
  "passed": true,
  "commands_replayed": 27,
  "provider_calls": 0,
  "comparison": "Full ordered receipts and scoped observations; exact integers, float abs 1e-8 / rel 1e-9"
}
```

Usage: `{"input_tokens": 575689, "output_tokens": 3029, "total_tokens": 578718, "cache_read_input_tokens": 514048}`. Completed provider responses: 23; inference prepares started: 23. Elapsed: 59.937 s. Failure: `None`. Physical guard faults: **0**.

Final state available: `True`. Final observe error: `None`. When final state is unavailable, the final entry below is only the **last valid recorded sample**, not a claim about the faulted state.

Initial / peak-lift / final (or last-valid) object observations:

**initial**
```json
{"time_s":0.0,"tcp_scene_m":[0.17948789856238756,0.04133750402782843,-0.011797376693026839],"cube":{"angular_speed_rad_s":0.0,"asset_id":"cube-asset","asset_version":null,"body_origin_scene_m":[0.22,0.015,-0.025],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":0.0,"name":"cube","rotation_scene_xyzw":[-0.7071067811865475,0.0,0.0,0.7071067811865476],"source_digest":"8fbb7c03948300e7f097fc7077b85da956864075a4895e9a346cc52e18eaf97d"},"forces":{"cube":[0.0,0.0]},"target":[0.2,0.0005,0.1]}
```

**peak_lift_observation**
```json
{"time_s":7.927999999999349,"tcp_scene_m":[0.20007829748721018,0.06488746982630891,0.09441276640235742],"cube":{"angular_speed_rad_s":0.05084901011099408,"asset_id":"cube-asset","asset_version":null,"body_origin_scene_m":[0.1963465012022665,0.05880567602500706,0.09878966964879514],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":0.009345710492151915,"name":"cube","rotation_scene_xyzw":[-0.6475942411396728,-0.25817061928337615,-0.24920883982793224,0.6722087356864574],"source_digest":"8fbb7c03948300e7f097fc7077b85da956864075a4895e9a346cc52e18eaf97d"},"forces":{"cube":[39.30239730724594,39.15759801104017]},"target":[0.2,0.0005,0.1]}
```

**final**
```json
{"time_s":13.458000000001164,"tcp_scene_m":[0.20371002416331951,0.06471402037563721,0.09554032371838853],"cube":{"angular_speed_rad_s":2.1352858166402317e-16,"asset_id":"cube-asset","asset_version":null,"body_origin_scene_m":[0.20126191660583084,0.014938798431985392,0.09861510795102296],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":2.478118995235232e-16,"name":"cube","rotation_scene_xyzw":[-0.6626057148645299,-0.24688796371809116,-0.24688796371809116,0.6626057148645298],"source_digest":"8fbb7c03948300e7f097fc7077b85da956864075a4895e9a346cc52e18eaf97d"},"forces":{"cube":[0.0,0.0]},"target":[0.2,0.0005,0.1]}
```

Actual native commands and physical execution receipts:

| Tool | Agent-derived command/parameters | Receipt/status |
|---|---|---|
| check_reachability | `{"op":"check_reachability","position_scene_m":[0.22,0.08,-0.025],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":null,"receipt":{},"completion":null,"error":null,"measured_error_m":null}` |
| check_reachability | `{"op":"check_reachability","position_scene_m":[0.22,0.025,-0.025],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":null,"receipt":{},"completion":null,"error":null,"measured_error_m":null}` |
| check_reachability | `{"op":"check_reachability","position_scene_m":[0.22,0.015,-0.025],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":null,"receipt":{},"completion":null,"error":null,"measured_error_m":null}` |
| check_reachability | `{"op":"check_reachability","position_scene_m":[0.2,0.08,0.1],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":null,"receipt":{},"completion":null,"error":null,"measured_error_m":null}` |
| move_end_effector | `{"op":"move_end_effector","record_observations":true,"action":{"request_id":"agent-1","epoch":"so101-fixture","expected_revision":0,"action_id":"arm_joints","parameters":{}},"position_scene_m":[0.22,0.06,-0.025],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":"waiting_for_action","receipt":{"action_id":"arm_joints","error":null,"feedback_valid":true,"request_id":"agent-1","runtime_revision":688,"status":"completed","time_s":1.374000000000001},"completion":{"action_id":"arm_joints","contact_object":null,"dwell_s":0.20000000000000018,"status":"completed","time_s":1.374000000000001},"error":null,"measured_error_m":0.00028511833786352606}` |
| move_end_effector | `{"op":"move_end_effector","record_observations":true,"action":{"request_id":"agent-2","epoch":"so101-fixture","expected_revision":688,"action_id":"arm_joints","parameters":{}},"position_scene_m":[0.22,0.02,-0.025],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":"waiting_for_action","receipt":{"action_id":"arm_joints","error":null,"feedback_valid":true,"request_id":"agent-2","runtime_revision":1163,"status":"completed","time_s":2.321999999999966},"completion":{"action_id":"arm_joints","contact_object":null,"dwell_s":0.19999999999997797,"status":"completed","time_s":2.321999999999966},"error":null,"measured_error_m":0.00027017229091388017}` |
| set_gripper | `{"op":"set_gripper","record_observations":true,"action":{"request_id":"agent-3","epoch":"so101-fixture","expected_revision":1163,"action_id":"close_gripper","parameters":{"position":-5.0}}}` | `{"status":"waiting_for_action","receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"agent-3","runtime_revision":2598,"status":"completed","time_s":5.1899999999996504},"completion":{"action_id":"close_gripper","contact_object":"task_cube","dwell_s":0.19999999999997797,"status":"completed","time_s":5.1899999999996504},"error":null,"measured_error_m":null}` |
| move_end_effector | `{"op":"move_end_effector","record_observations":true,"action":{"request_id":"agent-4","epoch":"so101-fixture","expected_revision":2598,"action_id":"arm_joints","parameters":{}},"position_scene_m":[0.22,0.065,-0.025],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":"waiting_for_action","receipt":{"action_id":"arm_joints","error":null,"feedback_valid":true,"request_id":"agent-4","runtime_revision":3118,"status":"completed","time_s":6.227999999999536},"completion":{"action_id":"arm_joints","contact_object":null,"dwell_s":0.19999999999997797,"status":"completed","time_s":6.227999999999536},"error":null,"measured_error_m":0.00035019650671981974}` |
| check_reachability | `{"op":"check_reachability","position_scene_m":[0.2004,0.065,0.0943],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":null,"receipt":{},"completion":null,"error":null,"measured_error_m":null}` |
| check_reachability | `{"op":"check_reachability","position_scene_m":[0.2004,0.022,0.0943],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":null,"receipt":{},"completion":null,"error":null,"measured_error_m":null}` |
| move_end_effector | `{"op":"move_end_effector","record_observations":true,"action":{"request_id":"agent-5","epoch":"so101-fixture","expected_revision":3118,"action_id":"arm_joints","parameters":{}},"position_scene_m":[0.2004,0.065,0.0943],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":"waiting_for_action","receipt":{"action_id":"arm_joints","error":null,"feedback_valid":true,"request_id":"agent-5","runtime_revision":4065,"status":"completed","time_s":8.119999999999381},"completion":{"action_id":"arm_joints","contact_object":null,"dwell_s":0.20000000000003126,"status":"completed","time_s":8.119999999999381},"error":null,"measured_error_m":0.0002613835444442378}` |
| move_end_effector | `{"op":"move_end_effector","record_observations":true,"action":{"request_id":"agent-6","epoch":"so101-fixture","expected_revision":4065,"action_id":"arm_joints","parameters":{}},"position_scene_m":[0.2038,0.0221,0.0956],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":"waiting_for_action","receipt":{"action_id":"arm_joints","error":null,"feedback_valid":true,"request_id":"agent-6","runtime_revision":4556,"status":"completed","time_s":9.099999999999708},"completion":{"action_id":"arm_joints","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":9.099999999999708},"error":null,"measured_error_m":0.0003214858756253042}` |
| set_gripper | `{"op":"set_gripper","record_observations":true,"action":{"request_id":"agent-7","epoch":"so101-fixture","expected_revision":4556,"action_id":"open_gripper","parameters":{}}}` | `{"status":"waiting_for_action","receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"agent-7","runtime_revision":5991,"status":"completed","time_s":11.968000000000666},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":11.968000000000666},"error":null,"measured_error_m":null}` |
| move_end_effector | `{"op":"move_end_effector","record_observations":true,"action":{"request_id":"agent-8","epoch":"so101-fixture","expected_revision":5991,"action_id":"arm_joints","parameters":{}},"position_scene_m":[0.2038,0.065,0.0956],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":"waiting_for_action","receipt":{"action_id":"arm_joints","error":null,"feedback_valid":true,"request_id":"agent-8","runtime_revision":6487,"status":"completed","time_s":12.958000000000997},"completion":{"action_id":"arm_joints","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":12.958000000000997},"error":null,"measured_error_m":0.00030589299894306644}` |
| wait | `{"op":"wait","epoch":"so101-fixture","expected_revision":6487,"seconds":0.5,"record_observations":true}` | `{"status":null,"receipt":{},"completion":null,"error":null,"measured_error_m":null}` |

All tool calls (including reads), results, messages and dense intermediate observations are retained in [session.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/final-baseline/session.json.gz). The compact [actions.json](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/final-baseline/actions.json) includes every native mutation/IK command.

### initial-autonomous

Objective: **Pick up the orange cube and place it on the green target area.**

Type: autonomous placement. Source: `6e6067d46d99eba1d22398fa1cf96bc9661f9f40`. Fixture: `/tmp/forma57-generic`.

[Full sanitized session](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/initial-autonomous/session.json.gz), [metadata](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/initial-autonomous/metadata.json), [stderr](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/initial-autonomous/stderr.log).

Independent evaluator:
```json
{
  "passed": true,
  "kind": "object_placement",
  "checks": {
    "protocol_completed": true,
    "no_terminal_fault": true,
    "time_advanced": true,
    "completed_action": true,
    "lifted": true,
    "retained": true,
    "released": true,
    "positioned": true,
    "resting_height": true,
    "final_settled": true,
    "settling_dwell": true
  },
  "metrics": {
    "maximum_lift_m": 0.05155977081454538,
    "retention_s": 2.6599999999999353,
    "final_settling_s": 3.450000000001152,
    "horizontal_error_m": 0.0017725421896885455,
    "height_error_m": 6.12015680146339e-05
  },
  "observations": 673,
  "failures": [],
  "source": "independent_trace_evaluation"
}
```

Deterministic replay:
```json
{
  "passed": true,
  "commands_replayed": 21,
  "provider_calls": 0
}
```

Usage: `{"input_tokens": 453939, "output_tokens": 2805, "total_tokens": 456744, "cache_read_input_tokens": 396800}`. Completed provider responses: 21; inference prepares started: None. Elapsed: 59.348 s. Failure: `None`. Physical guard faults: **0**.

Final state available: `True`. Final observe error: `None`. When final state is unavailable, the final entry below is only the **last valid recorded sample**, not a claim about the faulted state.

Initial / peak-lift / final (or last-valid) object observations:

**initial**
```json
{"time_s":0.0,"tcp_scene_m":[0.17948789856238756,0.04133750402782843,-0.011797376693026839],"cube":{"angular_speed_rad_s":0.0,"asset_id":"cube-asset","asset_version":null,"body_origin_scene_m":[0.22,0.015,-0.025],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":0.0,"name":"cube","rotation_scene_xyzw":[-0.7071067811865475,0.0,0.0,0.7071067811865476],"source_digest":"8fbb7c03948300e7f097fc7077b85da956864075a4895e9a346cc52e18eaf97d"},"forces":{"cube":[0.0,0.0]},"target":[0.2,0.0005,0.1]}
```

**peak_lift_observation**
```json
{"time_s":6.153999999999544,"tcp_scene_m":[0.22021573173508524,0.07463983322739193,-0.02508934275959539],"cube":{"angular_speed_rad_s":0.0399443476281193,"asset_id":"cube-asset","asset_version":null,"body_origin_scene_m":[0.21986328961853235,0.06655977081454538,-0.019512277564680658],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":0.01874671296542308,"name":"cube","rotation_scene_xyzw":[-0.6888622518426644,-0.02149686864456168,-0.020470894617577683,0.7242842156904209],"source_digest":"8fbb7c03948300e7f097fc7077b85da956864075a4895e9a346cc52e18eaf97d"},"forces":{"cube":[38.33817360280013,38.30410306715338]},"target":[0.2,0.0005,0.1]}
```

**final**
```json
{"time_s":13.362000000001132,"tcp_scene_m":[0.20349707961144442,0.07453786986488374,0.09543167393422067],"cube":{"angular_speed_rad_s":5.978742540097254e-16,"asset_id":"cube-asset","asset_version":null,"body_origin_scene_m":[0.2012101736589311,0.014938798431985367,0.09870486080691873],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":2.4769380373862186e-16,"name":"cube","rotation_scene_xyzw":[-0.6626922010215938,-0.2466557250605694,-0.2466557250605694,0.6626922010215942],"source_digest":"8fbb7c03948300e7f097fc7077b85da956864075a4895e9a346cc52e18eaf97d"},"forces":{"cube":[0.0,0.0]},"target":[0.2,0.0005,0.1]}
```

Actual native commands and physical execution receipts:

| Tool | Agent-derived command/parameters | Receipt/status |
|---|---|---|
| check_reachability | `{"op":"check_reachability","position_scene_m":[0.22,0.06,-0.025],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":null,"receipt":{},"completion":null,"error":null,"measured_error_m":null}` |
| move_end_effector | `{"op":"move_end_effector","record_observations":true,"action":{"request_id":"agent-1","epoch":"so101-fixture","expected_revision":0,"action_id":"arm_joints","parameters":{}},"position_scene_m":[0.22,0.06,-0.025],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":"waiting_for_action","receipt":{"action_id":"arm_joints","error":null,"feedback_valid":true,"request_id":"agent-1","runtime_revision":688,"status":"completed","time_s":1.374000000000001},"completion":{"action_id":"arm_joints","contact_object":null,"dwell_s":0.20000000000000018,"status":"completed","time_s":1.374000000000001},"error":null,"measured_error_m":0.00028511833786352606}` |
| move_end_effector | `{"op":"move_end_effector","record_observations":true,"action":{"request_id":"agent-2","epoch":"so101-fixture","expected_revision":688,"action_id":"arm_joints","parameters":{}},"position_scene_m":[0.22,0.022,-0.025],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":"waiting_for_action","receipt":{"action_id":"arm_joints","error":null,"feedback_valid":true,"request_id":"agent-2","runtime_revision":1145,"status":"completed","time_s":2.28599999999997},"completion":{"action_id":"arm_joints","contact_object":null,"dwell_s":0.19999999999997797,"status":"completed","time_s":2.28599999999997},"error":null,"measured_error_m":0.00024566861374687325}` |
| set_gripper | `{"op":"set_gripper","record_observations":true,"action":{"request_id":"agent-3","epoch":"so101-fixture","expected_revision":1145,"action_id":"close_gripper","parameters":{"position":-5.0}}}` | `{"status":"waiting_for_action","receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"agent-3","runtime_revision":2580,"status":"completed","time_s":5.153999999999654},"completion":{"action_id":"close_gripper","contact_object":"task_cube","dwell_s":0.19999999999997797,"status":"completed","time_s":5.153999999999654},"error":null,"measured_error_m":null}` |
| move_end_effector | `{"op":"move_end_effector","record_observations":true,"action":{"request_id":"agent-4","epoch":"so101-fixture","expected_revision":2580,"action_id":"arm_joints","parameters":{}},"position_scene_m":[0.2203,0.075,-0.0251],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":"waiting_for_action","receipt":{"action_id":"arm_joints","error":null,"feedback_valid":true,"request_id":"agent-4","runtime_revision":3174,"status":"completed","time_s":6.339999999999524},"completion":{"action_id":"arm_joints","contact_object":null,"dwell_s":0.19999999999997797,"status":"completed","time_s":6.339999999999524},"error":null,"measured_error_m":0.0005470806325788071}` |
| check_reachability | `{"op":"check_reachability","position_scene_m":[0.2004,0.074,0.0944],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":null,"receipt":{},"completion":null,"error":null,"measured_error_m":null}` |
| move_end_effector | `{"op":"move_end_effector","record_observations":true,"action":{"request_id":"agent-5","epoch":"so101-fixture","expected_revision":3174,"action_id":"arm_joints","parameters":{}},"position_scene_m":[0.2004,0.074,0.0944],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":"waiting_for_action","receipt":{"action_id":"arm_joints","error":null,"feedback_valid":true,"request_id":"agent-5","runtime_revision":4122,"status":"completed","time_s":8.23399999999942},"completion":{"action_id":"arm_joints","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":8.23399999999942},"error":null,"measured_error_m":0.00026211621758683896}` |
| move_end_effector | `{"op":"move_end_effector","record_observations":true,"action":{"request_id":"agent-6","epoch":"so101-fixture","expected_revision":4122,"action_id":"arm_joints","parameters":{}},"position_scene_m":[0.2038,0.024,0.0956],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":"waiting_for_action","receipt":{"action_id":"arm_joints","error":null,"feedback_valid":true,"request_id":"agent-6","runtime_revision":4682,"status":"completed","time_s":9.351999999999792},"completion":{"action_id":"arm_joints","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":9.351999999999792},"error":null,"measured_error_m":0.0004694658678838374}` |
| set_gripper | `{"op":"set_gripper","record_observations":true,"action":{"request_id":"agent-7","epoch":"so101-fixture","expected_revision":4682,"action_id":"open_gripper","parameters":{}}}` | `{"status":"waiting_for_action","receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"agent-7","runtime_revision":6117,"status":"completed","time_s":12.22000000000075},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":12.22000000000075},"error":null,"measured_error_m":null}` |
| move_end_effector | `{"op":"move_end_effector","record_observations":true,"action":{"request_id":"agent-8","epoch":"so101-fixture","expected_revision":6117,"action_id":"arm_joints","parameters":{}},"position_scene_m":[0.2036,0.075,0.0955],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":"waiting_for_action","receipt":{"action_id":"arm_joints","error":null,"feedback_valid":true,"request_id":"agent-8","runtime_revision":6689,"status":"completed","time_s":13.362000000001132},"completion":{"action_id":"arm_joints","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":13.362000000001132},"error":null,"measured_error_m":0.0004783568954534716}` |

All tool calls (including reads), results, messages and dense intermediate observations are retained in [session.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/initial-autonomous/session.json.gz). The compact [actions.json](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/initial-autonomous/actions.json) includes every native mutation/IK command.

### operator-cancellation

Objective: **Pick up the orange cube and place it on the green target area.**

Type: cancellation control. Source: `intermediate working tree before early-cancellation fix`. Fixture: `/tmp/forma57-generic`.

[Full sanitized session](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/operator-cancellation/session.json.gz), [metadata](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/operator-cancellation/metadata.json), [stderr](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/operator-cancellation/stderr.log).

Early SIGINT terminated this attempt before evidence summary/handler registration. Exit -2 is preserved as a failed cancellation-control experiment, not a physical success. The handler registration was moved before native startup and retested.

### operator-cancellation-fixed

Objective: **Pick up the orange cube and place it on the green target area.**

Type: cancellation control. Source: `aa36704d341fef722eee88d428a36b620a1a2ea9`. Fixture: `/tmp/forma57-generic`.

[Full sanitized session](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/operator-cancellation-fixed/session.json.gz), [metadata](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/operator-cancellation-fixed/metadata.json), [stderr](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/operator-cancellation-fixed/stderr.log).

Independent evaluator:
```json
{
  "passed": false,
  "kind": "object_placement",
  "checks": {
    "protocol_completed": false,
    "no_terminal_fault": true,
    "time_advanced": false,
    "completed_action": false,
    "lifted": false,
    "retained": false,
    "released": false,
    "positioned": false,
    "resting_height": true,
    "final_settled": false,
    "settling_dwell": false
  },
  "metrics": {
    "maximum_lift_m": 0.0,
    "retention_s": 0.0,
    "final_settling_s": 0.0,
    "horizontal_error_m": 0.12658988901172163,
    "height_error_m": 1.734723475976807e-18
  },
  "observations": 1,
  "failures": [
    "protocol_completed",
    "time_advanced",
    "completed_action",
    "lifted",
    "retained",
    "released",
    "positioned",
    "final_settled",
    "settling_dwell"
  ],
  "source": "independent_trace_evaluation"
}
```

Deterministic replay:
```json
{
  "passed": true,
  "commands_replayed": 2,
  "provider_calls": 0,
  "comparison": "Full ordered receipts and scoped observations; exact integers, float abs 1e-8 / rel 1e-9"
}
```

Usage: `{"input_tokens": 0, "output_tokens": 0, "total_tokens": 0, "cache_read_input_tokens": 0}`. Completed provider responses: 0; inference prepares started: 0. Elapsed: 0.004 s. Failure: `Session cancelled by operator`. Physical guard faults: **0**.

Final state available: `True`. Final observe error: `None`. When final state is unavailable, the final entry below is only the **last valid recorded sample**, not a claim about the faulted state.

Initial / peak-lift / final (or last-valid) object observations:

**initial**
```json
{"time_s":0.0,"tcp_scene_m":[0.17948789856238756,0.04133750402782843,-0.011797376693026839],"cube":{"angular_speed_rad_s":0.0,"asset_id":"cube-asset","asset_version":null,"body_origin_scene_m":[0.22,0.015,-0.025],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":0.0,"name":"cube","rotation_scene_xyzw":[-0.7071067811865475,0.0,0.0,0.7071067811865476],"source_digest":"8fbb7c03948300e7f097fc7077b85da956864075a4895e9a346cc52e18eaf97d"},"forces":{"cube":[0.0,0.0]},"target":[0.2,0.0005,0.1]}
```

**peak_lift_observation**
```json
{"time_s":0.0,"tcp_scene_m":[0.17948789856238756,0.04133750402782843,-0.011797376693026839],"cube":{"angular_speed_rad_s":0.0,"asset_id":"cube-asset","asset_version":null,"body_origin_scene_m":[0.22,0.015,-0.025],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":0.0,"name":"cube","rotation_scene_xyzw":[-0.7071067811865475,0.0,0.0,0.7071067811865476],"source_digest":"8fbb7c03948300e7f097fc7077b85da956864075a4895e9a346cc52e18eaf97d"},"forces":{"cube":[0.0,0.0]},"target":[0.2,0.0005,0.1]}
```

**final**
```json
{"time_s":0.0,"tcp_scene_m":[0.17948789856238756,0.04133750402782843,-0.011797376693026839],"cube":{"angular_speed_rad_s":0.0,"asset_id":"cube-asset","asset_version":null,"body_origin_scene_m":[0.22,0.015,-0.025],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":0.0,"name":"cube","rotation_scene_xyzw":[-0.7071067811865475,0.0,0.0,0.7071067811865476],"source_digest":"8fbb7c03948300e7f097fc7077b85da956864075a4895e9a346cc52e18eaf97d"},"forces":{"cube":[0.0,0.0]},"target":[0.2,0.0005,0.1]}
```

Actual native commands and physical execution receipts:

| Tool | Agent-derived command/parameters | Receipt/status |
|---|---|---|

All tool calls (including reads), results, messages and dense intermediate observations are retained in [session.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/operator-cancellation-fixed/session.json.gz). The compact [actions.json](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/operator-cancellation-fixed/actions.json) includes every native mutation/IK command.

### operator-cancellation-inference

Objective: **Pick up the orange cube and place it on the green target area.**

Type: cancellation control. Source: `aa36704d341fef722eee88d428a36b620a1a2ea9`. Fixture: `/tmp/forma57-generic`.

[Full sanitized session](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/operator-cancellation-inference/session.json.gz), [metadata](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/operator-cancellation-inference/metadata.json), [stderr](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/operator-cancellation-inference/stderr.log).

Independent evaluator:
```json
{
  "passed": false,
  "kind": "object_placement",
  "checks": {
    "protocol_completed": false,
    "no_terminal_fault": true,
    "time_advanced": false,
    "completed_action": false,
    "lifted": false,
    "retained": false,
    "released": false,
    "positioned": false,
    "resting_height": true,
    "final_settled": false,
    "settling_dwell": false
  },
  "metrics": {
    "maximum_lift_m": 0.0,
    "retention_s": 0.0,
    "final_settling_s": 0.0,
    "horizontal_error_m": 0.12658988901172163,
    "height_error_m": 1.734723475976807e-18
  },
  "observations": 1,
  "failures": [
    "protocol_completed",
    "time_advanced",
    "completed_action",
    "lifted",
    "retained",
    "released",
    "positioned",
    "final_settled",
    "settling_dwell"
  ],
  "source": "independent_trace_evaluation"
}
```

Deterministic replay:
```json
{
  "passed": true,
  "commands_replayed": 3,
  "provider_calls": 0,
  "comparison": "Full ordered receipts and scoped observations; exact integers, float abs 1e-8 / rel 1e-9"
}
```

Usage: `{"input_tokens": 556, "output_tokens": 13, "total_tokens": 569, "cache_read_input_tokens": 0}`. Completed provider responses: 1; inference prepares started: 2. Elapsed: 6.432 s. Failure: `Session cancelled by operator`. Physical guard faults: **0**.

Final state available: `True`. Final observe error: `None`. When final state is unavailable, the final entry below is only the **last valid recorded sample**, not a claim about the faulted state.

Initial / peak-lift / final (or last-valid) object observations:

**initial**
```json
{"time_s":0.0,"tcp_scene_m":[0.17948789856238756,0.04133750402782843,-0.011797376693026839],"cube":{"angular_speed_rad_s":0.0,"asset_id":"cube-asset","asset_version":null,"body_origin_scene_m":[0.22,0.015,-0.025],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":0.0,"name":"cube","rotation_scene_xyzw":[-0.7071067811865475,0.0,0.0,0.7071067811865476],"source_digest":"8fbb7c03948300e7f097fc7077b85da956864075a4895e9a346cc52e18eaf97d"},"forces":{"cube":[0.0,0.0]},"target":[0.2,0.0005,0.1]}
```

**peak_lift_observation**
```json
{"time_s":0.0,"tcp_scene_m":[0.17948789856238756,0.04133750402782843,-0.011797376693026839],"cube":{"angular_speed_rad_s":0.0,"asset_id":"cube-asset","asset_version":null,"body_origin_scene_m":[0.22,0.015,-0.025],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":0.0,"name":"cube","rotation_scene_xyzw":[-0.7071067811865475,0.0,0.0,0.7071067811865476],"source_digest":"8fbb7c03948300e7f097fc7077b85da956864075a4895e9a346cc52e18eaf97d"},"forces":{"cube":[0.0,0.0]},"target":[0.2,0.0005,0.1]}
```

**final**
```json
{"time_s":0.0,"tcp_scene_m":[0.17948789856238756,0.04133750402782843,-0.011797376693026839],"cube":{"angular_speed_rad_s":0.0,"asset_id":"cube-asset","asset_version":null,"body_origin_scene_m":[0.22,0.015,-0.025],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":0.0,"name":"cube","rotation_scene_xyzw":[-0.7071067811865475,0.0,0.0,0.7071067811865476],"source_digest":"8fbb7c03948300e7f097fc7077b85da956864075a4895e9a346cc52e18eaf97d"},"forces":{"cube":[0.0,0.0]},"target":[0.2,0.0005,0.1]}
```

Actual native commands and physical execution receipts:

| Tool | Agent-derived command/parameters | Receipt/status |
|---|---|---|

All tool calls (including reads), results, messages and dense intermediate observations are retained in [session.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/operator-cancellation-inference/session.json.gz). The compact [actions.json](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/operator-cancellation-inference/actions.json) includes every native mutation/IK command.

### varied-placement

Objective: **Move the orange cube onto the green target, release it, and leave the gripper clear of the cube.**

Type: autonomous placement. Source: `intermediate working tree before early-cancellation fix`. Fixture: `/tmp/forma58-variant`.

[Full sanitized session](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/varied-placement/session.json.gz), [metadata](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/varied-placement/metadata.json), [stderr](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/varied-placement/stderr.log).

Independent evaluator:
```json
{
  "passed": true,
  "kind": "object_placement",
  "checks": {
    "protocol_completed": true,
    "no_terminal_fault": true,
    "time_advanced": true,
    "completed_action": true,
    "lifted": true,
    "retained": true,
    "released": true,
    "positioned": true,
    "resting_height": true,
    "final_settled": true,
    "settling_dwell": true
  },
  "metrics": {
    "maximum_lift_m": 0.04172157224091784,
    "retention_s": 1.807999999998998,
    "final_settling_s": 4.847999999997313,
    "horizontal_error_m": 0.0012397828623874516,
    "height_error_m": 6.120156801459574e-05
  },
  "observations": 1404,
  "failures": [],
  "source": "independent_trace_evaluation"
}
```

Deterministic replay:
```json
{
  "passed": true,
  "commands_replayed": 30,
  "provider_calls": 0,
  "comparison": "Full ordered receipts and scoped observations; exact integers, float abs 1e-8 / rel 1e-9"
}
```

Usage: `{"input_tokens": 868360, "output_tokens": 3639, "total_tokens": 871999, "cache_read_input_tokens": 786432}`. Completed provider responses: 29; inference prepares started: 29. Elapsed: 79.504 s. Failure: `None`. Physical guard faults: **0**.

Final state available: `True`. Final observe error: `None`. When final state is unavailable, the final entry below is only the **last valid recorded sample**, not a claim about the faulted state.

Initial / peak-lift / final (or last-valid) object observations:

**initial**
```json
{"time_s":0.0,"tcp_scene_m":[0.17948789856238756,0.04133750402782843,-0.011797376693026839],"cube":{"angular_speed_rad_s":0.0,"asset_id":"cube-asset","asset_version":null,"body_origin_scene_m":[0.21,0.015,-0.015],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":0.0,"name":"cube","rotation_scene_xyzw":[-0.7071067811865475,0.0,0.0,0.7071067811865476],"source_digest":"ec5c6e6831de04909cb71f0947f8c6cf7395de2f67d8d0bd9c629ebf2aed3fc7"},"forces":{"cube":[0.0,0.0]},"target":[0.22,0.0005,0.08]}
```

**peak_lift_observation**
```json
{"time_s":20.74599999999938,"tcp_scene_m":[0.2206910083620499,0.0703911222239261,0.02488090734640681],"cube":{"angular_speed_rad_s":0.4479935637733963,"asset_id":"cube-asset","asset_version":null,"body_origin_scene_m":[0.2188547144758796,0.05672157224091784,0.030003143990366975],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":0.07535470295309844,"name":"cube","rotation_scene_xyzw":[-0.6684896091381188,-0.1147498272317602,-0.11058248126453933,0.726447268879183],"source_digest":"ec5c6e6831de04909cb71f0947f8c6cf7395de2f67d8d0bd9c629ebf2aed3fc7"},"forces":{"cube":[39.430551714692655,37.87052069527294]},"target":[0.22,0.0005,0.08]}
```

**final**
```json
{"time_s":27.957999999995383,"tcp_scene_m":[0.17994152548483922,0.07991877685947103,0.01997910315057963],"cube":{"angular_speed_rad_s":1.1466700362602739e-15,"asset_id":"cube-asset","asset_version":null,"body_origin_scene_m":[0.22080244903566076,0.014938798431985405,0.07905494069443408],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":2.490213144214082e-16,"name":"cube","rotation_scene_xyzw":[-0.6771495364990975,-0.20363817230337214,-0.20363817230337214,0.6771495364990969],"source_digest":"ec5c6e6831de04909cb71f0947f8c6cf7395de2f67d8d0bd9c629ebf2aed3fc7"},"forces":{"cube":[0.0,0.0]},"target":[0.22,0.0005,0.08]}
```

Actual native commands and physical execution receipts:

| Tool | Agent-derived command/parameters | Receipt/status |
|---|---|---|
| check_reachability | `{"op":"check_reachability","position_scene_m":[0.21,0.045,-0.015],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":null,"receipt":{},"completion":null,"error":null,"measured_error_m":null}` |
| move_end_effector | `{"op":"move_end_effector","record_observations":true,"action":{"request_id":"agent-1","epoch":"so101-fixture","expected_revision":0,"action_id":"arm_joints","parameters":{}},"position_scene_m":[0.21,0.045,-0.015],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":"waiting_for_action","receipt":{"action_id":"arm_joints","error":null,"feedback_valid":true,"request_id":"agent-1","runtime_revision":446,"status":"completed","time_s":0.8900000000000007},"completion":{"action_id":"arm_joints","contact_object":null,"dwell_s":0.20000000000000018,"status":"completed","time_s":0.8900000000000007},"error":null,"measured_error_m":0.0001773985397507296}` |
| set_gripper | `{"op":"set_gripper","record_observations":true,"action":{"request_id":"agent-2","epoch":"so101-fixture","expected_revision":446,"action_id":"close_gripper","parameters":{"position":-5.0}}}` | `{"status":"waiting_for_action","receipt":{"action_id":"close_gripper","error":"Action timed out without satisfying physical completion conditions","feedback_valid":true,"request_id":"agent-2","runtime_revision":6447,"status":"timed_out","time_s":12.890000000000974},"completion":null,"error":null,"measured_error_m":null}` |
| set_gripper | `{"op":"set_gripper","record_observations":true,"action":{"request_id":"agent-3","epoch":"so101-fixture","expected_revision":6447,"action_id":"open_gripper","parameters":{}}}` | `{"status":"waiting_for_action","receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"agent-3","runtime_revision":7882,"status":"completed","time_s":15.758000000001932},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":15.758000000001932},"error":null,"measured_error_m":null}` |
| check_reachability | `{"op":"check_reachability","position_scene_m":[0.21,0.027,-0.015],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":null,"receipt":{},"completion":null,"error":null,"measured_error_m":null}` |
| move_end_effector | `{"op":"move_end_effector","record_observations":true,"action":{"request_id":"agent-4","epoch":"so101-fixture","expected_revision":7882,"action_id":"arm_joints","parameters":{}},"position_scene_m":[0.21,0.027,-0.015],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":"waiting_for_action","receipt":{"action_id":"arm_joints","error":null,"feedback_valid":true,"request_id":"agent-4","runtime_revision":8156,"status":"completed","time_s":16.304000000001842},"completion":{"action_id":"arm_joints","contact_object":null,"dwell_s":0.19999999999988916,"status":"completed","time_s":16.304000000001842},"error":null,"measured_error_m":0.00013960635875268765}` |
| set_gripper | `{"op":"set_gripper","record_observations":true,"action":{"request_id":"agent-5","epoch":"so101-fixture","expected_revision":8156,"action_id":"close_gripper","parameters":{"position":-5.0}}}` | `{"status":"waiting_for_action","receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"agent-5","runtime_revision":9591,"status":"completed","time_s":19.172000000000253},"completion":{"action_id":"close_gripper","contact_object":"task_cube","dwell_s":0.19999999999988916,"status":"completed","time_s":19.172000000000253},"error":null,"measured_error_m":null}` |
| move_end_effector | `{"op":"move_end_effector","record_observations":true,"action":{"request_id":"agent-6","epoch":"so101-fixture","expected_revision":9591,"action_id":"arm_joints","parameters":{}},"position_scene_m":[0.2103,0.07,-0.0151],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":"waiting_for_action","receipt":{"action_id":"arm_joints","error":null,"feedback_valid":true,"request_id":"agent-6","runtime_revision":10099,"status":"completed","time_s":20.18599999999969},"completion":{"action_id":"arm_joints","contact_object":null,"dwell_s":0.19999999999988916,"status":"completed","time_s":20.18599999999969},"error":null,"measured_error_m":0.0003176407889597137}` |
| check_reachability | `{"op":"check_reachability","position_scene_m":[0.2206,0.07,0.0747],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":null,"receipt":{},"completion":null,"error":null,"measured_error_m":null}` |
| check_reachability | `{"op":"check_reachability","position_scene_m":[0.2206,0.0285,0.0747],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":null,"receipt":{},"completion":null,"error":null,"measured_error_m":null}` |
| move_end_effector | `{"op":"move_end_effector","record_observations":true,"action":{"request_id":"agent-7","epoch":"so101-fixture","expected_revision":10099,"action_id":"arm_joints","parameters":{}},"position_scene_m":[0.2206,0.07,0.0747],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":"waiting_for_action","receipt":{"action_id":"arm_joints","error":null,"feedback_valid":true,"request_id":"agent-7","runtime_revision":10797,"status":"completed","time_s":21.57999999999892},"completion":{"action_id":"arm_joints","contact_object":null,"dwell_s":0.19999999999988916,"status":"completed","time_s":21.57999999999892},"error":null,"measured_error_m":0.00016798603850877068}` |
| move_end_effector | `{"op":"move_end_effector","record_observations":true,"action":{"request_id":"agent-8","epoch":"so101-fixture","expected_revision":10797,"action_id":"arm_joints","parameters":{}},"position_scene_m":[0.2232,0.0295,0.0755],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":"waiting_for_action","receipt":{"action_id":"arm_joints","error":null,"feedback_valid":true,"request_id":"agent-8","runtime_revision":11263,"status":"completed","time_s":22.509999999998403},"completion":{"action_id":"arm_joints","contact_object":null,"dwell_s":0.19999999999988916,"status":"completed","time_s":22.509999999998403},"error":null,"measured_error_m":0.00018026824532811056}` |
| set_gripper | `{"op":"set_gripper","record_observations":true,"action":{"request_id":"agent-9","epoch":"so101-fixture","expected_revision":11263,"action_id":"open_gripper","parameters":{}}}` | `{"status":"waiting_for_action","receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"agent-9","runtime_revision":12698,"status":"completed","time_s":25.377999999996813},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.19999999999988916,"status":"completed","time_s":25.377999999996813},"error":null,"measured_error_m":null}` |
| check_reachability | `{"op":"check_reachability","position_scene_m":[0.18,0.08,0.02],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":null,"receipt":{},"completion":null,"error":null,"measured_error_m":null}` |
| move_end_effector | `{"op":"move_end_effector","record_observations":true,"action":{"request_id":"agent-10","epoch":"so101-fixture","expected_revision":12698,"action_id":"arm_joints","parameters":{}},"position_scene_m":[0.2231,0.08,0.0754],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":"waiting_for_action","receipt":{"action_id":"arm_joints","error":null,"feedback_valid":true,"request_id":"agent-10","runtime_revision":13262,"status":"completed","time_s":26.50399999999619},"completion":{"action_id":"arm_joints","contact_object":null,"dwell_s":0.19999999999988916,"status":"completed","time_s":26.50399999999619},"error":null,"measured_error_m":0.0004658830927391112}` |
| move_end_effector | `{"op":"move_end_effector","record_observations":true,"action":{"request_id":"agent-11","epoch":"so101-fixture","expected_revision":13262,"action_id":"arm_joints","parameters":{}},"position_scene_m":[0.18,0.08,0.02],"tool_z_scene":[0.0,1.0,0.0]}` | `{"status":"waiting_for_action","receipt":{"action_id":"arm_joints","error":null,"feedback_valid":true,"request_id":"agent-11","runtime_revision":13990,"status":"completed","time_s":27.957999999995383},"completion":{"action_id":"arm_joints","contact_object":null,"dwell_s":0.19999999999988916,"status":"completed","time_s":27.957999999995383},"error":null,"measured_error_m":0.00010224062693652794}` |

All tool calls (including reads), results, messages and dense intermediate observations are retained in [session.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/varied-placement/session.json.gz). The compact [actions.json](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/varied-placement/actions.json) includes every native mutation/IK command.

Recorded measured state replay (not generated imagery or interpolated trajectories):

![varied-placement](https://github.com/Mapped-Assembly/FormaRust/raw/refs/heads/feat/embodied-p4-session/evidence/embodied-agent-session/varied-placement/execution.gif)

## Physical validity

The pinned P3 SO-101 fixture uses native MuJoCo 3.3.7, real mesh collisions, contacts, friction and gravity. Initial variant placements are authored before startup. No teleportation, attachments, welds, live pose writes or weakened validation were used. Penetration and joint guards remain unchanged. Every evaluator/replay invocation is independent of inference and uses the preserved command stream.

## Limitations and budget semantics

These are tabletop SO-101 demonstrations, not arbitrary-task or hardware reliability claims. The model sees structured state and package capabilities, not camera vision. Tool-Z IK is not a full six-DOF or collision-free path planner. Dense samples establish sampled retention/settling, not continuous-time guarantees. Replay is deterministic for this pinned binary/fixture; floating values are compared with abs 1e-8 / rel 1e-9 tolerance; integers and structure are exact.

The 1,000,000 reported-token stop is checked before new inference and can be crossed by the last response; it is not a hard monetary cap. Cancelled in-flight requests may be billed without returned usage. API cost was not returned. Native calls are synchronous but bounded to a 15-second read timeout, so Ctrl-C may be delayed while a call finishes. An external 300-second process-group watchdog protects the full trial. Append-only journals preserve interrupted commands.

## Reproduction and evidence

Follow `docs/embodied-agent-session.md`: build native and Goose, prepare the pinned P3 fixture, configure the authorized model/key in environment variables, run `live_reasoning --session`, then independently run evaluator and replay. Varied placement uses `prepare-so101-manipulation.py ... --cube-xy .21 .015 --target-xy .22 -.08`.

Large uncompressed sessions/journals and meshes are outside Git. Published gzip traces are sanitized and lossless relative to the published content; manifest hashes are in `sha256.json`. The GIF renderer loads recorded joint/free-body poses into a separate rendering-only model and does not step physics. Summary: [summary.json](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p4-session/evidence/embodied-agent-session/summary.json).
