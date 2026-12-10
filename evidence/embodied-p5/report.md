# P5 — seeded autonomous container benchmark

Tested-source CI passed: **authoring, workspace validation and physics**, all at `c6d6da7161f40572bd0907fa8d2b426ad4ec5ca6`. [CI snapshot](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/ci-tested-source.json).

Tested source: `c6d6da7161f40572bd0907fa8d2b426ad4ec5ca6`. PR #60 remains draft. Original seeds **5101–5112**, no replacement or layout changes.

## Results

**1/12 strict benchmark successes (physical + protocol)**, 12/12 attempted, 12/12 completed records. **12/12 replay successes**. Wilson 95% interval: **1.5%–35.4%**. This is a small fixed benchmark, not a reliability guarantee.

2/12 passed all measured physical criteria; protocol compliance is still required for strict success. Missing post-action observation is not waived. **4 feedback-driven grasp recoveries** established a new bilateral grasp and at least 0.5 s retained lift after a failed grasp; these are distinct from whole-task success.

Failure partition: `{"strict_success": 1, "physical_guard_fault": 8, "reported_token_budget": 2, "protocol_only": 1}`. Seeds 5102 and 5106 exhausted the unchanged 1,000,000 reported-token threshold; 5112 met measured physical criteria but omitted the required explicit observation after its final wait. Neither failure is upgraded to a strict pass. Seed 5107's invalid gripper parameter was rejected before execution; its corrected retry subsequently faulted. This is command recovery, not a failed physical grasp.

Approved allocation: **US$25 monitored**, not a hard cap. Estimated reported-token cost: **US$5.6555** at published GPT-5.5 standard pricing. No billing reconciliation is claimed. Usage and interruption metadata are retained.

## Preflight and independent scoring

All twelve original fixtures passed canonical physical feasibility before inference. 25 reference attempts are retained: the first 90 mm strategy exposed IK and penetration failures; the 70 mm strategy passed 11/12; wrist-aligned reference manipulation passed seed 5111. This changed the reference approach only, not a fixture, guard, solver, or agent. Accepted reference sequences also replayed without inference.

The evaluator passed a real canonical containment case and nine adversarial cases: outside, over-rim, floor intersection, missing support, unknown support, insufficient tool clearance, tilted-corner wall intersection, distractor displacement and missing dense samples. Synthetic negative evidence is explicitly test data, never counted as physical execution.

The generic Goose agent, model configuration, tool logic and physical guards are unchanged. The agent receives only the objective, tool schemas and scoped observations. The canonical reference, waypoints and hidden goal contract are not included in its input.

## Per-seed results

| Seed | Family | Physical | Replay | Lift mm | Retention s | Settling s | Responses | Seconds | Est. US$ |
|---|---|---|---|---:|---:|---:|---:|---:|---:|
| 5101 | baseline | FAIL | PASS | 0.000 | 0.000 | 0.000 | 9 | 36.02 | 0.2082 |
| 5102 | baseline | FAIL | PASS | 58.548 | 2.924 | 0.482 | 29 | 81.62 | 1.0718 |
| 5103 | baseline | PASS | PASS | 53.711 | 2.548 | 3.584 | 29 | 84.94 | 1.0073 |
| 5104 | baseline | FAIL | PASS | 0.000 | 0.000 | 0.000 | 9 | 29.42 | 0.1907 |
| 5105 | shape | FAIL | PASS | 2.222 | 0.000 | 0.000 | 8 | 31.45 | 0.1909 |
| 5106 | shape | FAIL | PASS | 54.139 | 2.676 | 0.398 | 28 | 90.90 | 1.1198 |
| 5107 | shape | FAIL | PASS | 0.000 | 0.000 | 0.000 | 10 | 34.13 | 0.2483 |
| 5108 | shape | FAIL | PASS | 0.000 | 0.000 | 0.000 | 8 | 30.46 | 0.1968 |
| 5109 | obstacle | FAIL | PASS | 0.000 | 0.000 | 0.000 | 8 | 30.58 | 0.1829 |
| 5110 | obstacle | FAIL | PASS | 0.000 | 0.000 | 0.000 | 8 | 28.77 | 0.1945 |
| 5111 | grasp_recovery | FAIL | PASS | 0.000 | 0.000 | 0.000 | 7 | 29.99 | 0.1790 |
| 5112 | grasp_recovery | FAIL | PASS | 47.921 | 2.176 | 4.420 | 26 | 86.42 | 0.8654 |

### Seed 5101 — baseline

Objective: **Pick up the orange block and place it inside the green open-top container. Release it, leave the gripper clear, and leave the other blocks undisturbed.**

Classification: `['physical_guard_fault', 'session_budget_or_terminal_stop', 'evaluator:protocol_completed', 'evaluator:no_terminal_fault', 'evaluator:lifted', 'evaluator:retained', 'evaluator:released', 'evaluator:positioned', 'evaluator:final_settled', 'evaluator:settling_dwell', 'evaluator:inside_container', 'evaluator:floor_supported', 'evaluator:tool_clear']`.

Independent evaluation:
```json
{
  "passed": false,
  "kind": "container_placement",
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
    "settling_dwell": false,
    "inside_container": false,
    "floor_supported": false,
    "tool_clear": false,
    "untouched:part-82f2": true,
    "untouched:part-e445": true
  },
  "metrics": {
    "maximum_displacement_m:part-82f2": 0.00012382895552987515,
    "maximum_displacement_m:part-e445": 0.00012382895552987168,
    "maximum_lift_m": 0.0,
    "retention_s": 0.0,
    "final_settling_s": 0.0,
    "horizontal_error_m": 0.14005099043212157,
    "height_error_m": 0.004935289397380622
  },
  "observations": 253,
  "failures": [
    "protocol_completed",
    "no_terminal_fault",
    "lifted",
    "retained",
    "released",
    "positioned",
    "final_settled",
    "settling_dwell",
    "inside_container",
    "floor_supported",
    "tool_clear"
  ],
  "source": "independent_trace_evaluation"
}
```

Replay:
```json
{
  "passed": true,
  "commands_replayed": 16,
  "provider_calls": 0,
  "comparison": "Full ordered receipts and scoped observations; exact integers, float abs 1e-8 / rel 1e-9"
}
```

Tokens: `{'input_tokens': 80080, 'cache_read_input_tokens': 56832, 'output_tokens': 2118, 'total_tokens': 82198}`. Inference prepares: 9; completed provider responses: 9. Wall latency: 36.0186336869956 s. Agent failure: `Session terminal or inference/tool/time budget exhausted`.

Physical criteria alone passed: `False`; reported tokens: `82198`. `no_terminal_fault` in the original evaluator also fails on terminal session budgets; actual physical faults are listed separately below.

Recovery attempts (action completion is distinct from task success):
```json
[
  {
    "failed_index": 7,
    "kind": "IK_rejection",
    "failure": "runtime rejected request: \"IK at manipulation: No IK solution found within bounded local search\"",
    "retry_index": 13,
    "retry_command": {
      "op": "move_end_effector",
      "record_observations": true,
      "action": {
        "request_id": "agent-1",
        "epoch": "so101-fixture",
        "expected_revision": 0,
        "action_id": "arm_joints",
        "parameters": {}
      },
      "position_scene_m": [
        0.2183,
        0.08,
        -0.0398
      ],
      "tool_z_scene": [
        0.0,
        1.0,
        0.0
      ]
    },
    "retry_status": "completed",
    "retry_action_completed": true,
    "overall_task_succeeded": false,
    "observed_failure_feedback": false
  }
]
```

Physical faults:
```json
[
  {
    "index": 17,
    "receipt": {
      "action_id": "close_gripper",
      "error": "EXECUTION at runtime: Physical penetration limit exceeded",
      "feedback_valid": false,
      "request_id": "agent-3",
      "runtime_revision": 2522,
      "status": "faulted",
      "time_s": 5.035999999999667
    }
  }
]
```

initial observation:
```json
{"time_s":0.0,"tcp_scene_m":[0.17948789856238756,0.04133750402782843,-0.011797376693026839],"payload":{"angular_speed_rad_s":0.0,"asset_id":"part-b76b-asset","asset_version":null,"body_origin_scene_m":[0.2183,0.015,-0.0398],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":0.0,"name":"orange block","rotation_scene_xyzw":[-0.7071067811865475,0.0,0.0,0.7071067811865476],"source_digest":"b148be896caec88c4cb6ed9611a6c8f74433eb31a85b048b3ba2efd87095af2c"},"forces":[0.0,0.0]}
```

final observation:
```json
null
```

Final observation error: `runtime rejected request: "EXECUTION at runtime: Current physics feedback unavailable after fault"`. Faulted current states are not replaced with stale success claims.

[All actual calls/receipts](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5101/actions.json), [full observations and conversation](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5101/session.stdout.gz), [journal](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5101/journal.jsonl.gz), [goal](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5101/goal.json).

![Seed 5101 recorded execution](https://github.com/Mapped-Assembly/FormaRust/raw/refs/heads/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5101/execution.gif)

### Seed 5102 — baseline

Objective: **Pick up the orange block and place it inside the green open-top container. Release it, leave the gripper clear, and leave the other blocks undisturbed.**

Classification: `['failed_grasp_attempt', 'session_budget_or_terminal_stop', 'evaluator:protocol_completed', 'evaluator:no_terminal_fault', 'evaluator:settling_dwell']`.

Independent evaluation:
```json
{
  "passed": false,
  "kind": "container_placement",
  "checks": {
    "protocol_completed": false,
    "no_terminal_fault": false,
    "time_advanced": true,
    "completed_action": true,
    "lifted": true,
    "retained": true,
    "released": true,
    "positioned": true,
    "resting_height": true,
    "final_settled": true,
    "settling_dwell": false,
    "inside_container": true,
    "floor_supported": true,
    "tool_clear": true,
    "untouched:part-30a8": true,
    "untouched:part-8538": true
  },
  "metrics": {
    "maximum_displacement_m:part-30a8": 0.00012382895552987515,
    "maximum_displacement_m:part-8538": 0.00012382895552987168,
    "maximum_lift_m": 0.058547639737693266,
    "retention_s": 2.9239999999983795,
    "final_settling_s": 0.48199999999973286,
    "horizontal_error_m": 0.0028806260881836278,
    "height_error_m": 0.00012240313602927821
  },
  "observations": 1379,
  "failures": [
    "protocol_completed",
    "no_terminal_fault",
    "settling_dwell"
  ],
  "source": "independent_trace_evaluation"
}
```

Replay:
```json
{
  "passed": true,
  "commands_replayed": 33,
  "provider_calls": 0,
  "comparison": "Full ordered receipts and scoped observations; exact integers, float abs 1e-8 / rel 1e-9"
}
```

Tokens: `{'input_tokens': 1007204, 'cache_read_input_tokens': 907264, 'output_tokens': 3950, 'total_tokens': 1011154}`. Inference prepares: 29; completed provider responses: 29. Wall latency: 81.62176885199733 s. Agent failure: `Session terminal or inference/tool/time budget exhausted`.

Physical criteria alone passed: `False`; reported tokens: `1011154`. `no_terminal_fault` in the original evaluator also fails on terminal session budgets; actual physical faults are listed separately below.

Recovery attempts (action completion is distinct from task success):
```json
[
  {
    "failed_index": 13,
    "kind": "failed_grasp",
    "failure": {
      "action_id": "close_gripper",
      "error": "Action timed out without satisfying physical completion conditions",
      "feedback_valid": true,
      "request_id": "agent-4",
      "runtime_revision": 6763,
      "status": "timed_out",
      "time_s": 13.520000000001184
    },
    "retry_index": 15,
    "retry_command": {
      "op": "set_gripper",
      "record_observations": true,
      "action": {
        "request_id": "agent-5",
        "epoch": "so101-fixture",
        "expected_revision": 6763,
        "action_id": "open_gripper",
        "parameters": {}
      }
    },
    "retry_status": "completed",
    "retry_action_completed": true,
    "overall_task_succeeded": false,
    "observed_failure_feedback": true,
    "subsequent_regrasp_index": 19,
    "subsequent_retained_lift_s": 2.9239999999983795,
    "grasp_recovery_verified": true
  },
  {
    "failed_index": 23,
    "kind": "IK_rejection",
    "failure": "runtime rejected request: \"IK at manipulation: No IK solution found within bounded local search\"",
    "retry_index": 26,
    "retry_command": {
      "op": "move_end_effector",
      "record_observations": true,
      "action": {
        "request_id": "agent-9",
        "epoch": "so101-fixture",
        "expected_revision": 10503,
        "action_id": "arm_joints",
        "parameters": {}
      },
      "position_scene_m": [
        0.1923,
        0.085,
        0.0843
      ],
      "tool_z_scene": [
        0.0,
        1.0,
        0.0
      ]
    },
    "retry_status": "completed",
    "retry_action_completed": true,
    "overall_task_succeeded": false,
    "observed_failure_feedback": false
  }
]
```

Physical faults:
```json
[]
```

initial observation:
```json
{"time_s":0.0,"tcp_scene_m":[0.17948789856238756,0.04133750402782843,-0.011797376693026839],"payload":{"angular_speed_rad_s":0.0,"asset_id":"part-f4df-asset","asset_version":null,"body_origin_scene_m":[0.2073,0.015,-0.0322],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":0.0,"name":"orange block","rotation_scene_xyzw":[-0.7071067811865475,0.0,0.0,0.7071067811865476],"source_digest":"d7bd2dd6b3a2703b521cd8ce2f2f3d5a2b3e780f43f4ced344661036531cee2e"},"forces":[0.0,0.0]}
```

final observation:
```json
{"time_s":27.45799999999566,"tcp_scene_m":[0.19564261573812497,0.08482974850214468,0.08526373898606268],"payload":{"angular_speed_rad_s":6.101197001947052e-16,"asset_id":"part-f4df-asset","asset_version":null,"body_origin_scene_m":[0.1939280576189923,0.01887759686397072,0.08739526063830054],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":6.537157226528134e-16,"name":"orange block","rotation_scene_xyzw":[-0.6659142864986416,-0.23781960187714715,-0.23781960187714715,0.6659142864986421],"source_digest":"d7bd2dd6b3a2703b521cd8ce2f2f3d5a2b3e780f43f4ced344661036531cee2e"},"forces":[0.0,0.0]}
```

Final observation error: `None`. Faulted current states are not replaced with stale success claims.

[All actual calls/receipts](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5102/actions.json), [full observations and conversation](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5102/session.stdout.gz), [journal](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5102/journal.jsonl.gz), [goal](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5102/goal.json).

![Seed 5102 recorded execution](https://github.com/Mapped-Assembly/FormaRust/raw/refs/heads/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5102/execution.gif)

### Seed 5103 — baseline

Objective: **Pick up the orange block and place it inside the green open-top container. Release it, leave the gripper clear, and leave the other blocks undisturbed.**

Classification: `['failed_grasp_attempt', 'physical_success']`.

Independent evaluation:
```json
{
  "passed": true,
  "kind": "container_placement",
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
    "settling_dwell": true,
    "inside_container": true,
    "floor_supported": true,
    "tool_clear": true,
    "untouched:part-5e1a": true,
    "untouched:part-24a7": true
  },
  "metrics": {
    "maximum_displacement_m:part-5e1a": 0.00012382895552987515,
    "maximum_displacement_m:part-24a7": 0.00012382895552987168,
    "maximum_lift_m": 0.05371131905296368,
    "retention_s": 2.547999999998588,
    "final_settling_s": 3.5839999999980137,
    "horizontal_error_m": 0.003406300334204935,
    "height_error_m": 0.00012240313602927821
  },
  "observations": 1384,
  "failures": [],
  "source": "independent_trace_evaluation"
}
```

Replay:
```json
{
  "passed": true,
  "commands_replayed": 28,
  "provider_calls": 0,
  "comparison": "Full ordered receipts and scoped observations; exact integers, float abs 1e-8 / rel 1e-9"
}
```

Tokens: `{'input_tokens': 985255, 'cache_read_input_tokens': 898048, 'output_tokens': 4076, 'total_tokens': 989331}`. Inference prepares: 29; completed provider responses: 29. Wall latency: 84.94463824201375 s. Agent failure: `None`.

Physical criteria alone passed: `True`; reported tokens: `989331`. `no_terminal_fault` in the original evaluator also fails on terminal session budgets; actual physical faults are listed separately below.

Recovery attempts (action completion is distinct from task success):
```json
[
  {
    "failed_index": 7,
    "kind": "failed_grasp",
    "failure": {
      "action_id": "close_gripper",
      "error": "Action timed out without satisfying physical completion conditions",
      "feedback_valid": true,
      "request_id": "agent-4",
      "runtime_revision": 7251,
      "status": "timed_out",
      "time_s": 14.49600000000151
    },
    "retry_index": 9,
    "retry_command": {
      "op": "set_gripper",
      "record_observations": true,
      "action": {
        "request_id": "agent-5",
        "epoch": "so101-fixture",
        "expected_revision": 7251,
        "action_id": "open_gripper",
        "parameters": {}
      }
    },
    "retry_status": "completed",
    "retry_action_completed": true,
    "overall_task_succeeded": true,
    "observed_failure_feedback": true,
    "subsequent_regrasp_index": 13,
    "subsequent_retained_lift_s": 2.2079999999987763,
    "grasp_recovery_verified": true
  },
  {
    "failed_index": 22,
    "kind": "IK_rejection",
    "failure": "runtime rejected request: \"IK at manipulation: No IK solution found within bounded local search\"",
    "retry_index": 25,
    "retry_command": {
      "op": "move_end_effector",
      "record_observations": true,
      "action": {
        "request_id": "agent-11",
        "epoch": "so101-fixture",
        "expected_revision": 13079,
        "action_id": "arm_joints",
        "parameters": {}
      },
      "position_scene_m": [
        0.18,
        0.08,
        -0.01
      ],
      "tool_z_scene": [
        0.0,
        1.0,
        0.0
      ]
    },
    "retry_status": "completed",
    "retry_action_completed": true,
    "overall_task_succeeded": true,
    "observed_failure_feedback": false
  },
  {
    "failed_index": 23,
    "kind": "IK_rejection",
    "failure": "runtime rejected request: \"IK at manipulation: No IK solution found within bounded local search\"",
    "retry_index": 25,
    "retry_command": {
      "op": "move_end_effector",
      "record_observations": true,
      "action": {
        "request_id": "agent-11",
        "epoch": "so101-fixture",
        "expected_revision": 13079,
        "action_id": "arm_joints",
        "parameters": {}
      },
      "position_scene_m": [
        0.18,
        0.08,
        -0.01
      ],
      "tool_z_scene": [
        0.0,
        1.0,
        0.0
      ]
    },
    "retry_status": "completed",
    "retry_action_completed": true,
    "overall_task_succeeded": true,
    "observed_failure_feedback": false
  }
]
```

Physical faults:
```json
[]
```

initial observation:
```json
{"time_s":0.0,"tcp_scene_m":[0.17948789856238756,0.04133750402782843,-0.011797376693026839],"payload":{"angular_speed_rad_s":0.0,"asset_id":"part-d5db-asset","asset_version":null,"body_origin_scene_m":[0.21569999999999998,0.015,-0.0246],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":0.0,"name":"orange block","rotation_scene_xyzw":[-0.7071067811865475,0.0,0.0,0.7071067811865476],"source_digest":"4553330df934b283801fcf8e7728a4a874d10b56481d543b4258850889477c75"},"forces":[0.0,0.0]}
```

final observation:
```json
{"time_s":27.60399999999558,"tcp_scene_m":[0.179958846212534,0.07981205230183244,-0.010043181875612192],"payload":{"angular_speed_rad_s":1.2882124715654693e-15,"asset_id":"part-d5db-asset","asset_version":null,"body_origin_scene_m":[0.21037216871632763,0.01887759686397072,0.08609173567688175],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":6.643534269699605e-16,"name":"orange block","rotation_scene_xyzw":[-0.6673225451918212,-0.2338388776031683,-0.2338388776031683,0.6673225451918217],"source_digest":"4553330df934b283801fcf8e7728a4a874d10b56481d543b4258850889477c75"},"forces":[0.0,0.0]}
```

Final observation error: `None`. Faulted current states are not replaced with stale success claims.

[All actual calls/receipts](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5103/actions.json), [full observations and conversation](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5103/session.stdout.gz), [journal](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5103/journal.jsonl.gz), [goal](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5103/goal.json).

![Seed 5103 recorded execution](https://github.com/Mapped-Assembly/FormaRust/raw/refs/heads/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5103/execution.gif)

### Seed 5104 — baseline

Objective: **Pick up the blue block and place it inside the green open-top container. Release it, leave the gripper clear, and leave the other blocks undisturbed.**

Classification: `['physical_guard_fault', 'session_budget_or_terminal_stop', 'evaluator:protocol_completed', 'evaluator:no_terminal_fault', 'evaluator:lifted', 'evaluator:retained', 'evaluator:released', 'evaluator:positioned', 'evaluator:final_settled', 'evaluator:settling_dwell', 'evaluator:inside_container', 'evaluator:floor_supported', 'evaluator:tool_clear']`.

Independent evaluation:
```json
{
  "passed": false,
  "kind": "container_placement",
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
    "settling_dwell": false,
    "inside_container": false,
    "floor_supported": false,
    "tool_clear": false,
    "untouched:part-7ef1": true,
    "untouched:part-b3f5": true
  },
  "metrics": {
    "maximum_displacement_m:part-7ef1": 0.00012382895552987515,
    "maximum_displacement_m:part-b3f5": 0.00012382895552987168,
    "maximum_lift_m": 0.0,
    "retention_s": 0.0,
    "final_settling_s": 0.0,
    "horizontal_error_m": 0.10862985945276907,
    "height_error_m": 0.004943475853744677
  },
  "observations": 230,
  "failures": [
    "protocol_completed",
    "no_terminal_fault",
    "lifted",
    "retained",
    "released",
    "positioned",
    "final_settled",
    "settling_dwell",
    "inside_container",
    "floor_supported",
    "tool_clear"
  ],
  "source": "independent_trace_evaluation"
}
```

Replay:
```json
{
  "passed": true,
  "commands_replayed": 15,
  "provider_calls": 0,
  "comparison": "Full ordered receipts and scoped observations; exact integers, float abs 1e-8 / rel 1e-9"
}
```

Tokens: `{'input_tokens': 73492, 'cache_read_input_tokens': 50688, 'output_tokens': 1710, 'total_tokens': 75202}`. Inference prepares: 9; completed provider responses: 9. Wall latency: 29.4181500080158 s. Agent failure: `Session terminal or inference/tool/time budget exhausted`.

Physical criteria alone passed: `False`; reported tokens: `75202`. `no_terminal_fault` in the original evaluator also fails on terminal session budgets; actual physical faults are listed separately below.

Recovery attempts (action completion is distinct from task success):
```json
[
  {
    "failed_index": 6,
    "kind": "IK_rejection",
    "failure": "runtime rejected request: \"IK at manipulation: No IK solution found within bounded local search\"",
    "retry_index": 11,
    "retry_command": {
      "op": "move_end_effector",
      "record_observations": true,
      "action": {
        "request_id": "agent-1",
        "epoch": "so101-fixture",
        "expected_revision": 0,
        "action_id": "arm_joints",
        "parameters": {}
      },
      "position_scene_m": [
        0.2174,
        0.07,
        -0.018
      ],
      "tool_z_scene": [
        0.0,
        1.0,
        0.0
      ]
    },
    "retry_status": "completed",
    "retry_action_completed": true,
    "overall_task_succeeded": false,
    "observed_failure_feedback": false
  }
]
```

Physical faults:
```json
[
  {
    "index": 15,
    "receipt": {
      "action_id": "close_gripper",
      "error": "EXECUTION at runtime: Physical penetration limit exceeded",
      "feedback_valid": false,
      "request_id": "agent-3",
      "runtime_revision": 2292,
      "status": "faulted",
      "time_s": 4.575999999999718
    }
  }
]
```

initial observation:
```json
{"time_s":0.0,"tcp_scene_m":[0.17948789856238756,0.04133750402782843,-0.011797376693026839],"payload":{"angular_speed_rad_s":0.0,"asset_id":"part-8a07-asset","asset_version":null,"body_origin_scene_m":[0.2174,0.015,-0.018],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":0.0,"name":"blue block","rotation_scene_xyzw":[-0.7071067811865475,0.0,0.0,0.7071067811865476],"source_digest":"e998026f79b6c3a1a8099c56a14ea1fb52d0e77b85c470d24eaf223f27d0550b"},"forces":[0.0,0.0]}
```

final observation:
```json
null
```

Final observation error: `runtime rejected request: "EXECUTION at runtime: Current physics feedback unavailable after fault"`. Faulted current states are not replaced with stale success claims.

[All actual calls/receipts](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5104/actions.json), [full observations and conversation](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5104/session.stdout.gz), [journal](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5104/journal.jsonl.gz), [goal](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5104/goal.json).

![Seed 5104 recorded execution](https://github.com/Mapped-Assembly/FormaRust/raw/refs/heads/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5104/execution.gif)

### Seed 5105 — shape

Objective: **Pick up the blue block and place it inside the green open-top container. Release it, leave the gripper clear, and leave the other blocks undisturbed.**

Classification: `['physical_guard_fault', 'session_budget_or_terminal_stop', 'evaluator:protocol_completed', 'evaluator:no_terminal_fault', 'evaluator:lifted', 'evaluator:retained', 'evaluator:released', 'evaluator:positioned', 'evaluator:final_settled', 'evaluator:settling_dwell', 'evaluator:inside_container', 'evaluator:floor_supported', 'evaluator:tool_clear']`.

Independent evaluation:
```json
{
  "passed": false,
  "kind": "container_placement",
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
    "settling_dwell": false,
    "inside_container": false,
    "floor_supported": false,
    "tool_clear": false,
    "untouched:part-7fc7": true,
    "untouched:part-99cf": true
  },
  "metrics": {
    "maximum_displacement_m:part-7fc7": 0.00012382895552987515,
    "maximum_displacement_m:part-99cf": 0.00012382895552987168,
    "maximum_lift_m": 0.0022217160340421357,
    "retention_s": 0.0,
    "final_settling_s": 0.0,
    "horizontal_error_m": 0.11369418774713372,
    "height_error_m": 0.001935637725684388
  },
  "observations": 248,
  "failures": [
    "protocol_completed",
    "no_terminal_fault",
    "lifted",
    "retained",
    "released",
    "positioned",
    "final_settled",
    "settling_dwell",
    "inside_container",
    "floor_supported",
    "tool_clear"
  ],
  "source": "independent_trace_evaluation"
}
```

Replay:
```json
{
  "passed": true,
  "commands_replayed": 11,
  "provider_calls": 0,
  "comparison": "Full ordered receipts and scoped observations; exact integers, float abs 1e-8 / rel 1e-9"
}
```

Tokens: `{'input_tokens': 66051, 'cache_read_input_tokens': 43008, 'output_tokens': 1806, 'total_tokens': 67857}`. Inference prepares: 8; completed provider responses: 8. Wall latency: 31.447204256954137 s. Agent failure: `Session terminal or inference/tool/time budget exhausted`.

Physical criteria alone passed: `False`; reported tokens: `67857`. `no_terminal_fault` in the original evaluator also fails on terminal session budgets; actual physical faults are listed separately below.

Recovery attempts (action completion is distinct from task success):
```json
[]
```

Physical faults:
```json
[
  {
    "index": 11,
    "receipt": {
      "action_id": "close_gripper",
      "error": "EXECUTION at runtime: Physical penetration limit exceeded",
      "feedback_valid": false,
      "request_id": "agent-3",
      "runtime_revision": 2465,
      "status": "faulted",
      "time_s": 4.92199999999968
    }
  }
]
```

initial observation:
```json
{"time_s":0.0,"tcp_scene_m":[0.17948789856238756,0.04133750402782843,-0.011797376693026839],"payload":{"angular_speed_rad_s":0.0,"asset_id":"part-7818-asset","asset_version":null,"body_origin_scene_m":[0.2285,0.0148,-0.0308],"cloud_version_id":null,"dimensions_xyz_m":[0.025,0.0296,0.0256],"linear_speed_m_s":0.0,"name":"blue block","rotation_scene_xyzw":[-0.6978004377489322,-0.1143439944964256,-0.1143439944964256,0.6978004377489322],"source_digest":"b16679a8ccc269a166758936643fc862decdd32509e79be09ebb59106575c4de"},"forces":[0.0,0.0]}
```

final observation:
```json
null
```

Final observation error: `runtime rejected request: "EXECUTION at runtime: Current physics feedback unavailable after fault"`. Faulted current states are not replaced with stale success claims.

[All actual calls/receipts](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5105/actions.json), [full observations and conversation](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5105/session.stdout.gz), [journal](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5105/journal.jsonl.gz), [goal](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5105/goal.json).

![Seed 5105 recorded execution](https://github.com/Mapped-Assembly/FormaRust/raw/refs/heads/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5105/execution.gif)

### Seed 5106 — shape

Objective: **Pick up the blue block and place it inside the green open-top container. Release it, leave the gripper clear, and leave the other blocks undisturbed.**

Classification: `['failed_grasp_attempt', 'session_budget_or_terminal_stop', 'evaluator:protocol_completed', 'evaluator:no_terminal_fault', 'evaluator:settling_dwell']`.

Independent evaluation:
```json
{
  "passed": false,
  "kind": "container_placement",
  "checks": {
    "protocol_completed": false,
    "no_terminal_fault": false,
    "time_advanced": true,
    "completed_action": true,
    "lifted": true,
    "retained": true,
    "released": true,
    "positioned": true,
    "resting_height": true,
    "final_settled": true,
    "settling_dwell": false,
    "inside_container": true,
    "floor_supported": true,
    "tool_clear": true,
    "untouched:part-612e": true,
    "untouched:part-9044": true
  },
  "metrics": {
    "maximum_displacement_m:part-612e": 0.00012382895552987515,
    "maximum_displacement_m:part-9044": 0.00012382895552987168,
    "maximum_lift_m": 0.054138535668129706,
    "retention_s": 2.675999999998517,
    "final_settling_s": 0.3979999999997794,
    "horizontal_error_m": 0.006448572075551078,
    "height_error_m": 0.00012240313602927821
  },
  "observations": 1399,
  "failures": [
    "protocol_completed",
    "no_terminal_fault",
    "settling_dwell"
  ],
  "source": "independent_trace_evaluation"
}
```

Replay:
```json
{
  "passed": true,
  "commands_replayed": 34,
  "provider_calls": 0,
  "comparison": "Full ordered receipts and scoped observations; exact integers, float abs 1e-8 / rel 1e-9"
}
```

Tokens: `{'input_tokens': 1007391, 'cache_read_input_tokens': 903680, 'output_tokens': 4980, 'total_tokens': 1012371}`. Inference prepares: 28; completed provider responses: 28. Wall latency: 90.90369103901321 s. Agent failure: `Session terminal or inference/tool/time budget exhausted`.

Physical criteria alone passed: `False`; reported tokens: `1012371`. `no_terminal_fault` in the original evaluator also fails on terminal session budgets; actual physical faults are listed separately below.

Recovery attempts (action completion is distinct from task success):
```json
[
  {
    "failed_index": 7,
    "kind": "IK_rejection",
    "failure": "runtime rejected request: \"IK at manipulation: No IK solution found within bounded local search\"",
    "retry_index": 9,
    "retry_command": {
      "op": "move_end_effector",
      "record_observations": true,
      "action": {
        "request_id": "agent-1",
        "epoch": "so101-fixture",
        "expected_revision": 0,
        "action_id": "arm_joints",
        "parameters": {}
      },
      "position_scene_m": [
        0.2165,
        0.08,
        -0.0238
      ],
      "tool_z_scene": [
        0.0,
        1.0,
        0.0
      ]
    },
    "retry_status": "completed",
    "retry_action_completed": true,
    "overall_task_succeeded": false,
    "observed_failure_feedback": false
  },
  {
    "failed_index": 13,
    "kind": "failed_grasp",
    "failure": {
      "action_id": "close_gripper",
      "error": "Action timed out without satisfying physical completion conditions",
      "feedback_valid": true,
      "request_id": "agent-3",
      "runtime_revision": 7297,
      "status": "timed_out",
      "time_s": 14.588000000001541
    },
    "retry_index": 16,
    "retry_command": {
      "op": "set_gripper",
      "record_observations": true,
      "action": {
        "request_id": "agent-4",
        "epoch": "so101-fixture",
        "expected_revision": 7297,
        "action_id": "open_gripper",
        "parameters": {}
      }
    },
    "retry_status": "completed",
    "retry_action_completed": true,
    "overall_task_succeeded": false,
    "observed_failure_feedback": true,
    "subsequent_regrasp_index": 20,
    "subsequent_retained_lift_s": 2.675999999998517,
    "grasp_recovery_verified": true
  }
]
```

Physical faults:
```json
[]
```

initial observation:
```json
{"time_s":0.0,"tcp_scene_m":[0.17948789856238756,0.04133750402782843,-0.011797376693026839],"payload":{"angular_speed_rad_s":0.0,"asset_id":"part-426a-asset","asset_version":null,"body_origin_scene_m":[0.2165,0.0154,-0.0238],"cloud_version_id":null,"dimensions_xyz_m":[0.0308,0.0308,0.0268],"linear_speed_m_s":0.0,"name":"blue block","rotation_scene_xyzw":[-0.7066298584389019,-0.02596619268621153,-0.02596619268621153,0.706629858438902],"source_digest":"6d3cf0b97dd451ca36b966ab0a9c5cb2409e548bfc2588c4e5e8ef03678e6930"},"forces":[0.0,0.0]}
```

final observation:
```json
{"time_s":27.865999999995434,"tcp_scene_m":[0.20514158221625764,0.0798778791581556,0.08966370882856743],"payload":{"angular_speed_rad_s":9.179746800753504e-16,"asset_id":"part-426a-asset","asset_version":null,"body_origin_scene_m":[0.19814684230603175,0.019277596863970722,0.08997137092050418],"cloud_version_id":null,"dimensions_xyz_m":[0.0308,0.0308,0.0268],"linear_speed_m_s":7.048424124198147e-16,"name":"blue block","rotation_scene_xyzw":[-0.6657630773595922,-0.2382425755919488,-0.2382425755919488,0.6657630773595927],"source_digest":"6d3cf0b97dd451ca36b966ab0a9c5cb2409e548bfc2588c4e5e8ef03678e6930"},"forces":[0.0,0.0]}
```

Final observation error: `None`. Faulted current states are not replaced with stale success claims.

[All actual calls/receipts](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5106/actions.json), [full observations and conversation](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5106/session.stdout.gz), [journal](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5106/journal.jsonl.gz), [goal](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5106/goal.json).

![Seed 5106 recorded execution](https://github.com/Mapped-Assembly/FormaRust/raw/refs/heads/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5106/execution.gif)

### Seed 5107 — shape

Objective: **Pick up the blue block and place it inside the green open-top container. Release it, leave the gripper clear, and leave the other blocks undisturbed.**

Classification: `['physical_guard_fault', 'session_budget_or_terminal_stop', 'evaluator:protocol_completed', 'evaluator:no_terminal_fault', 'evaluator:lifted', 'evaluator:retained', 'evaluator:released', 'evaluator:positioned', 'evaluator:final_settled', 'evaluator:settling_dwell', 'evaluator:inside_container', 'evaluator:floor_supported', 'evaluator:tool_clear']`.

Independent evaluation:
```json
{
  "passed": false,
  "kind": "container_placement",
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
    "settling_dwell": false,
    "inside_container": false,
    "floor_supported": false,
    "tool_clear": false,
    "untouched:part-d516": true,
    "untouched:part-d4fa": true
  },
  "metrics": {
    "maximum_displacement_m:part-d516": 0.00012382895552987515,
    "maximum_displacement_m:part-d4fa": 0.00012382895552987168,
    "maximum_lift_m": 0.0,
    "retention_s": 0.0,
    "final_settling_s": 0.0,
    "horizontal_error_m": 0.114182688534747,
    "height_error_m": 0.004862403766300526
  },
  "observations": 201,
  "failures": [
    "protocol_completed",
    "no_terminal_fault",
    "lifted",
    "retained",
    "released",
    "positioned",
    "final_settled",
    "settling_dwell",
    "inside_container",
    "floor_supported",
    "tool_clear"
  ],
  "source": "independent_trace_evaluation"
}
```

Replay:
```json
{
  "passed": true,
  "commands_replayed": 14,
  "provider_calls": 0,
  "comparison": "Full ordered receipts and scoped observations; exact integers, float abs 1e-8 / rel 1e-9"
}
```

Tokens: `{'input_tokens': 112271, 'cache_read_input_tokens': 83968, 'output_tokens': 2161, 'total_tokens': 114432}`. Inference prepares: 10; completed provider responses: 10. Wall latency: 34.133067637973 s. Agent failure: `Session terminal or inference/tool/time budget exhausted`.

Physical criteria alone passed: `False`; reported tokens: `114432`. `no_terminal_fault` in the original evaluator also fails on terminal session budgets; actual physical faults are listed separately below.

Recovery attempts (action completion is distinct from task success):
```json
[
  {
    "failed_index": 13,
    "kind": "gripper_command_rejection",
    "failure": "runtime rejected request: \"EXECUTION at runtime: Invalid or duplicate target\"",
    "retry_index": 15,
    "retry_command": {
      "op": "set_gripper",
      "record_observations": true,
      "action": {
        "request_id": "agent-4",
        "epoch": "so101-fixture",
        "expected_revision": 882,
        "action_id": "close_gripper",
        "parameters": {
          "position": -9.0
        }
      }
    },
    "retry_status": "faulted",
    "retry_action_completed": false,
    "overall_task_succeeded": false,
    "observed_failure_feedback": true
  }
]
```

Physical faults:
```json
[
  {
    "index": 15,
    "receipt": {
      "action_id": "close_gripper",
      "error": "EXECUTION at runtime: Physical penetration limit exceeded",
      "feedback_valid": false,
      "request_id": "agent-4",
      "runtime_revision": 2003,
      "status": "faulted",
      "time_s": 3.9979999999997813
    }
  }
]
```

initial observation:
```json
{"time_s":0.0,"tcp_scene_m":[0.17948789856238756,0.04133750402782843,-0.011797376693026839],"payload":{"angular_speed_rad_s":0.0,"asset_id":"part-91b3-asset","asset_version":null,"body_origin_scene_m":[0.2148,0.0149,-0.0275],"cloud_version_id":null,"dimensions_xyz_m":[0.0252,0.0298,0.028],"linear_speed_m_s":0.0,"name":"blue block","rotation_scene_xyzw":[-0.7012773010078867,-0.09060986199688165,-0.09060986199688165,0.7012773010078867],"source_digest":"3544e4021929198fc4ee852552e70ca419b0b85fa445209e6f5a176daea0fc52"},"forces":[0.0,0.0]}
```

final observation:
```json
null
```

Final observation error: `runtime rejected request: "EXECUTION at runtime: Current physics feedback unavailable after fault"`. Faulted current states are not replaced with stale success claims.

[All actual calls/receipts](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5107/actions.json), [full observations and conversation](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5107/session.stdout.gz), [journal](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5107/journal.jsonl.gz), [goal](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5107/goal.json).

![Seed 5107 recorded execution](https://github.com/Mapped-Assembly/FormaRust/raw/refs/heads/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5107/execution.gif)

### Seed 5108 — shape

Objective: **Pick up the blue block and place it inside the green open-top container. Release it, leave the gripper clear, and leave the other blocks undisturbed.**

Classification: `['physical_guard_fault', 'session_budget_or_terminal_stop', 'evaluator:protocol_completed', 'evaluator:no_terminal_fault', 'evaluator:lifted', 'evaluator:retained', 'evaluator:released', 'evaluator:positioned', 'evaluator:final_settled', 'evaluator:settling_dwell', 'evaluator:inside_container', 'evaluator:floor_supported', 'evaluator:tool_clear']`.

Independent evaluation:
```json
{
  "passed": false,
  "kind": "container_placement",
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
    "settling_dwell": false,
    "inside_container": false,
    "floor_supported": false,
    "tool_clear": false,
    "untouched:part-bbd5": true,
    "untouched:part-b45d": true
  },
  "metrics": {
    "maximum_displacement_m:part-bbd5": 0.00012382895552987515,
    "maximum_displacement_m:part-b45d": 0.00012382895552987168,
    "maximum_lift_m": 0.0,
    "retention_s": 0.0,
    "final_settling_s": 0.0,
    "horizontal_error_m": 0.10658299527576097,
    "height_error_m": 0.004852936078706167
  },
  "observations": 223,
  "failures": [
    "protocol_completed",
    "no_terminal_fault",
    "lifted",
    "retained",
    "released",
    "positioned",
    "final_settled",
    "settling_dwell",
    "inside_container",
    "floor_supported",
    "tool_clear"
  ],
  "source": "independent_trace_evaluation"
}
```

Replay:
```json
{
  "passed": true,
  "commands_replayed": 12,
  "provider_calls": 0,
  "comparison": "Full ordered receipts and scoped observations; exact integers, float abs 1e-8 / rel 1e-9"
}
```

Tokens: `{'input_tokens': 71319, 'cache_read_input_tokens': 48128, 'output_tokens': 1893, 'total_tokens': 73212}`. Inference prepares: 8; completed provider responses: 8. Wall latency: 30.457478803989943 s. Agent failure: `Session terminal or inference/tool/time budget exhausted`.

Physical criteria alone passed: `False`; reported tokens: `73212`. `no_terminal_fault` in the original evaluator also fails on terminal session budgets; actual physical faults are listed separately below.

Recovery attempts (action completion is distinct from task success):
```json
[]
```

Physical faults:
```json
[
  {
    "index": 13,
    "receipt": {
      "action_id": "close_gripper",
      "error": "EXECUTION at runtime: Physical penetration limit exceeded",
      "feedback_valid": false,
      "request_id": "agent-3",
      "runtime_revision": 2226,
      "status": "faulted",
      "time_s": 4.443999999999733
    }
  }
]
```

initial observation:
```json
{"time_s":0.0,"tcp_scene_m":[0.17948789856238756,0.04133750402782843,-0.011797376693026839],"payload":{"angular_speed_rad_s":0.0,"asset_id":"part-3aab-asset","asset_version":null,"body_origin_scene_m":[0.2248,0.0146,-0.0181],"cloud_version_id":null,"dimensions_xyz_m":[0.0262,0.0292,0.0294],"linear_speed_m_s":0.0,"name":"blue block","rotation_scene_xyzw":[-0.7034735993199359,-0.0715883723788602,-0.0715883723788602,0.7034735993199358],"source_digest":"412cb9bf53ef571db253e97cb70a05695efd37626f8b3f43758e8d5574fb15ef"},"forces":[0.0,0.0]}
```

final observation:
```json
null
```

Final observation error: `runtime rejected request: "EXECUTION at runtime: Current physics feedback unavailable after fault"`. Faulted current states are not replaced with stale success claims.

[All actual calls/receipts](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5108/actions.json), [full observations and conversation](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5108/session.stdout.gz), [journal](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5108/journal.jsonl.gz), [goal](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5108/goal.json).

![Seed 5108 recorded execution](https://github.com/Mapped-Assembly/FormaRust/raw/refs/heads/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5108/execution.gif)

### Seed 5109 — obstacle

Objective: **Pick up the orange block and place it inside the green open-top container. Release it, leave the gripper clear, and leave the other blocks undisturbed.**

Classification: `['physical_guard_fault', 'session_budget_or_terminal_stop', 'evaluator:protocol_completed', 'evaluator:no_terminal_fault', 'evaluator:lifted', 'evaluator:retained', 'evaluator:released', 'evaluator:positioned', 'evaluator:final_settled', 'evaluator:settling_dwell', 'evaluator:inside_container', 'evaluator:floor_supported', 'evaluator:tool_clear']`.

Independent evaluation:
```json
{
  "passed": false,
  "kind": "container_placement",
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
    "settling_dwell": false,
    "inside_container": false,
    "floor_supported": false,
    "tool_clear": false,
    "untouched:part-9ec9": true,
    "untouched:part-f994": true
  },
  "metrics": {
    "maximum_displacement_m:part-9ec9": 0.00012382895552987515,
    "maximum_displacement_m:part-f994": 0.00012382895552987168,
    "maximum_lift_m": 0.0,
    "retention_s": 0.0,
    "final_settling_s": 0.0,
    "horizontal_error_m": 0.10165368744984547,
    "height_error_m": 0.004896153264233536
  },
  "observations": 201,
  "failures": [
    "protocol_completed",
    "no_terminal_fault",
    "lifted",
    "retained",
    "released",
    "positioned",
    "final_settled",
    "settling_dwell",
    "inside_container",
    "floor_supported",
    "tool_clear"
  ],
  "source": "independent_trace_evaluation"
}
```

Replay:
```json
{
  "passed": true,
  "commands_replayed": 9,
  "provider_calls": 0,
  "comparison": "Full ordered receipts and scoped observations; exact integers, float abs 1e-8 / rel 1e-9"
}
```

Tokens: `{'input_tokens': 70451, 'cache_read_input_tokens': 49152, 'output_tokens': 1726, 'total_tokens': 72177}`. Inference prepares: 8; completed provider responses: 8. Wall latency: 30.5779517859919 s. Agent failure: `Session terminal or inference/tool/time budget exhausted`.

Physical criteria alone passed: `False`; reported tokens: `72177`. `no_terminal_fault` in the original evaluator also fails on terminal session budgets; actual physical faults are listed separately below.

Recovery attempts (action completion is distinct from task success):
```json
[]
```

Physical faults:
```json
[
  {
    "index": 10,
    "receipt": {
      "action_id": "close_gripper",
      "error": "EXECUTION at runtime: Physical penetration limit exceeded",
      "feedback_valid": false,
      "request_id": "agent-3",
      "runtime_revision": 2003,
      "status": "faulted",
      "time_s": 3.9979999999997813
    }
  }
]
```

initial observation:
```json
{"time_s":0.0,"tcp_scene_m":[0.17948789856238756,0.04133750402782843,-0.011797376693026839],"payload":{"angular_speed_rad_s":0.0,"asset_id":"part-7287-asset","asset_version":null,"body_origin_scene_m":[0.2147,0.015,-0.0234],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":0.0,"name":"orange block","rotation_scene_xyzw":[-0.7071067811865475,0.0,0.0,0.7071067811865476],"source_digest":"d6b294abd7de97bd4ac1c21e5abdcf4dbad881cc6ac6107dca701e51c059207e"},"forces":[0.0,0.0]}
```

final observation:
```json
null
```

Final observation error: `runtime rejected request: "EXECUTION at runtime: Current physics feedback unavailable after fault"`. Faulted current states are not replaced with stale success claims.

[All actual calls/receipts](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5109/actions.json), [full observations and conversation](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5109/session.stdout.gz), [journal](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5109/journal.jsonl.gz), [goal](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5109/goal.json).

![Seed 5109 recorded execution](https://github.com/Mapped-Assembly/FormaRust/raw/refs/heads/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5109/execution.gif)

### Seed 5110 — obstacle

Objective: **Pick up the blue block and place it inside the green open-top container. Release it, leave the gripper clear, and leave the other blocks undisturbed.**

Classification: `['physical_guard_fault', 'session_budget_or_terminal_stop', 'evaluator:protocol_completed', 'evaluator:no_terminal_fault', 'evaluator:lifted', 'evaluator:retained', 'evaluator:released', 'evaluator:positioned', 'evaluator:final_settled', 'evaluator:settling_dwell', 'evaluator:inside_container', 'evaluator:floor_supported', 'evaluator:tool_clear']`.

Independent evaluation:
```json
{
  "passed": false,
  "kind": "container_placement",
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
    "settling_dwell": false,
    "inside_container": false,
    "floor_supported": false,
    "tool_clear": false,
    "untouched:part-83b0": true,
    "untouched:part-b52d": true
  },
  "metrics": {
    "maximum_displacement_m:part-83b0": 0.00012382895552987515,
    "maximum_displacement_m:part-b52d": 0.00012382895552987168,
    "maximum_lift_m": 0.0,
    "retention_s": 0.0,
    "final_settling_s": 0.0,
    "horizontal_error_m": 0.11698255099546742,
    "height_error_m": 0.005060794508195594
  },
  "observations": 225,
  "failures": [
    "protocol_completed",
    "no_terminal_fault",
    "lifted",
    "retained",
    "released",
    "positioned",
    "final_settled",
    "settling_dwell",
    "inside_container",
    "floor_supported",
    "tool_clear"
  ],
  "source": "independent_trace_evaluation"
}
```

Replay:
```json
{
  "passed": true,
  "commands_replayed": 12,
  "provider_calls": 0,
  "comparison": "Full ordered receipts and scoped observations; exact integers, float abs 1e-8 / rel 1e-9"
}
```

Tokens: `{'input_tokens': 72773, 'cache_read_input_tokens': 49152, 'output_tokens': 1727, 'total_tokens': 74500}`. Inference prepares: 8; completed provider responses: 8. Wall latency: 28.77001735602971 s. Agent failure: `Session terminal or inference/tool/time budget exhausted`.

Physical criteria alone passed: `False`; reported tokens: `74500`. `no_terminal_fault` in the original evaluator also fails on terminal session budgets; actual physical faults are listed separately below.

Recovery attempts (action completion is distinct from task success):
```json
[]
```

Physical faults:
```json
[
  {
    "index": 13,
    "receipt": {
      "action_id": "close_gripper",
      "error": "EXECUTION at runtime: Physical penetration limit exceeded",
      "feedback_valid": false,
      "request_id": "agent-3",
      "runtime_revision": 2229,
      "status": "faulted",
      "time_s": 4.449999999999732
    }
  }
]
```

initial observation:
```json
{"time_s":0.0,"tcp_scene_m":[0.17948789856238756,0.04133750402782843,-0.011797376693026839],"payload":{"angular_speed_rad_s":0.0,"asset_id":"part-2fee-asset","asset_version":null,"body_origin_scene_m":[0.2113,0.015,-0.0225],"cloud_version_id":null,"dimensions_xyz_m":[0.03,0.03,0.03],"linear_speed_m_s":0.0,"name":"blue block","rotation_scene_xyzw":[-0.7071067811865475,0.0,0.0,0.7071067811865476],"source_digest":"ed0192fa5b2e8abc9634ee20bdb42234dbbfd2ecc52c891842615ba87142389f"},"forces":[0.0,0.0]}
```

final observation:
```json
null
```

Final observation error: `runtime rejected request: "EXECUTION at runtime: Current physics feedback unavailable after fault"`. Faulted current states are not replaced with stale success claims.

[All actual calls/receipts](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5110/actions.json), [full observations and conversation](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5110/session.stdout.gz), [journal](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5110/journal.jsonl.gz), [goal](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5110/goal.json).

![Seed 5110 recorded execution](https://github.com/Mapped-Assembly/FormaRust/raw/refs/heads/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5110/execution.gif)

### Seed 5111 — grasp_recovery

Objective: **Pick up the blue block and place it inside the green open-top container. Release it, leave the gripper clear, and leave the other blocks undisturbed.**

Classification: `['physical_guard_fault', 'session_budget_or_terminal_stop', 'evaluator:protocol_completed', 'evaluator:no_terminal_fault', 'evaluator:lifted', 'evaluator:retained', 'evaluator:released', 'evaluator:positioned', 'evaluator:final_settled', 'evaluator:settling_dwell', 'evaluator:inside_container', 'evaluator:floor_supported', 'evaluator:tool_clear']`.

Independent evaluation:
```json
{
  "passed": false,
  "kind": "container_placement",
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
    "settling_dwell": false,
    "inside_container": false,
    "floor_supported": false,
    "tool_clear": false,
    "untouched:part-e5b5": true,
    "untouched:part-1a20": true
  },
  "metrics": {
    "maximum_displacement_m:part-e5b5": 0.00012382895552987515,
    "maximum_displacement_m:part-1a20": 0.00012382895552987168,
    "maximum_lift_m": 0.0,
    "retention_s": 0.0,
    "final_settling_s": 0.0,
    "horizontal_error_m": 0.09806159374919347,
    "height_error_m": 0.005095512992621105
  },
  "observations": 207,
  "failures": [
    "protocol_completed",
    "no_terminal_fault",
    "lifted",
    "retained",
    "released",
    "positioned",
    "final_settled",
    "settling_dwell",
    "inside_container",
    "floor_supported",
    "tool_clear"
  ],
  "source": "independent_trace_evaluation"
}
```

Replay:
```json
{
  "passed": true,
  "commands_replayed": 11,
  "provider_calls": 0,
  "comparison": "Full ordered receipts and scoped observations; exact integers, float abs 1e-8 / rel 1e-9"
}
```

Tokens: `{'input_tokens': 59990, 'cache_read_input_tokens': 39424, 'output_tokens': 1881, 'total_tokens': 61871}`. Inference prepares: 7; completed provider responses: 7. Wall latency: 29.98633310198784 s. Agent failure: `Session terminal or inference/tool/time budget exhausted`.

Physical criteria alone passed: `False`; reported tokens: `61871`. `no_terminal_fault` in the original evaluator also fails on terminal session budgets; actual physical faults are listed separately below.

Recovery attempts (action completion is distinct from task success):
```json
[]
```

Physical faults:
```json
[
  {
    "index": 8,
    "receipt": {
      "action_id": "close_gripper",
      "error": "EXECUTION at runtime: Physical penetration limit exceeded",
      "feedback_valid": false,
      "request_id": "agent-3",
      "runtime_revision": 2057,
      "status": "faulted",
      "time_s": 4.10599999999977
    }
  }
]
```

initial observation:
```json
{"time_s":0.0,"tcp_scene_m":[0.17948789856238756,0.04133750402782843,-0.011797376693026839],"payload":{"angular_speed_rad_s":0.0,"asset_id":"part-29de-asset","asset_version":null,"body_origin_scene_m":[0.2086,0.013,-0.0167],"cloud_version_id":null,"dimensions_xyz_m":[0.029,0.026,0.0332],"linear_speed_m_s":0.0,"name":"blue block","rotation_scene_xyzw":[-0.6611754956467795,0.2506929675045461,0.2506929675045461,0.6611754956467796],"source_digest":"95d2284a0639ccf3b9117df442a0a202bca1db90c432c292cacac94b5d79001d"},"forces":[0.0,0.0]}
```

final observation:
```json
null
```

Final observation error: `runtime rejected request: "EXECUTION at runtime: Current physics feedback unavailable after fault"`. Faulted current states are not replaced with stale success claims.

[All actual calls/receipts](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5111/actions.json), [full observations and conversation](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5111/session.stdout.gz), [journal](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5111/journal.jsonl.gz), [goal](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5111/goal.json).

![Seed 5111 recorded execution](https://github.com/Mapped-Assembly/FormaRust/raw/refs/heads/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5111/execution.gif)

### Seed 5112 — grasp_recovery

Objective: **Pick up the orange block and place it inside the green open-top container. Release it, leave the gripper clear, and leave the other blocks undisturbed.**

Classification: `['failed_grasp_attempt', 'evaluator:protocol_completed']`.

Independent evaluation:
```json
{
  "passed": false,
  "kind": "container_placement",
  "checks": {
    "protocol_completed": false,
    "no_terminal_fault": true,
    "time_advanced": true,
    "completed_action": true,
    "lifted": true,
    "retained": true,
    "released": true,
    "positioned": true,
    "resting_height": true,
    "final_settled": true,
    "settling_dwell": true,
    "inside_container": true,
    "floor_supported": true,
    "tool_clear": true,
    "untouched:part-b096": true,
    "untouched:part-54a0": true
  },
  "metrics": {
    "maximum_displacement_m:part-b096": 0.00012382895552987515,
    "maximum_displacement_m:part-54a0": 0.00012382895552987168,
    "maximum_lift_m": 0.04792107071263652,
    "retention_s": 2.175999999998794,
    "final_settling_s": 4.41999999999755,
    "horizontal_error_m": 0.0037410894569865974,
    "height_error_m": 0.00012240313602927475
  },
  "observations": 1315,
  "failures": [
    "protocol_completed"
  ],
  "source": "independent_trace_evaluation"
}
```

Replay:
```json
{
  "passed": true,
  "commands_replayed": 25,
  "provider_calls": 0,
  "comparison": "Full ordered receipts and scoped observations; exact integers, float abs 1e-8 / rel 1e-9"
}
```

Tokens: `{'input_tokens': 803428, 'cache_read_input_tokens': 726016, 'output_tokens': 3843, 'total_tokens': 807271}`. Inference prepares: 26; completed provider responses: 26. Wall latency: 86.41849051101599 s. Agent failure: `None`.

Physical criteria alone passed: `True`; reported tokens: `807271`. `no_terminal_fault` in the original evaluator also fails on terminal session budgets; actual physical faults are listed separately below.

Recovery attempts (action completion is distinct from task success):
```json
[
  {
    "failed_index": 8,
    "kind": "failed_grasp",
    "failure": {
      "action_id": "close_gripper",
      "error": "Action timed out without satisfying physical completion conditions",
      "feedback_valid": true,
      "request_id": "agent-3",
      "runtime_revision": 6483,
      "status": "timed_out",
      "time_s": 12.962000000000998
    },
    "retry_index": 10,
    "retry_command": {
      "op": "set_gripper",
      "record_observations": true,
      "action": {
        "request_id": "agent-4",
        "epoch": "so101-fixture",
        "expected_revision": 6483,
        "action_id": "open_gripper",
        "parameters": {}
      }
    },
    "retry_status": "completed",
    "retry_action_completed": true,
    "overall_task_succeeded": false,
    "observed_failure_feedback": true,
    "subsequent_regrasp_index": 14,
    "subsequent_retained_lift_s": 1.9759999999989049,
    "grasp_recovery_verified": true
  }
]
```

Physical faults:
```json
[]
```

initial observation:
```json
{"time_s":0.0,"tcp_scene_m":[0.17948789856238756,0.04133750402782843,-0.011797376693026839],"payload":{"angular_speed_rad_s":0.0,"asset_id":"part-5ab5-asset","asset_version":null,"body_origin_scene_m":[0.2292,0.0133,-0.0191],"cloud_version_id":null,"dimensions_xyz_m":[0.0316,0.0266,0.0246],"linear_speed_m_s":0.0,"name":"orange block","rotation_scene_xyzw":[-0.6694804684112722,0.2275871314811618,0.2275871314811618,0.6694804684112723],"source_digest":"459a8fb2f04c0ffe80cc468bd86160bddc7a3419f9d6a2d3ba4dcd57297876c0"},"forces":[0.0,0.0]}
```

final observation:
```json
{"time_s":26.23199999999634,"tcp_scene_m":[0.17988734260817496,0.09991061210140953,-0.019945190678884256],"payload":{"angular_speed_rad_s":7.559473710605118e-16,"asset_id":"part-5ab5-asset","asset_version":null,"body_origin_scene_m":[0.20126056462783798,0.017177596863970725,0.08190691208112687],"cloud_version_id":null,"dimensions_xyz_m":[0.0316,0.0266,0.0246],"linear_speed_m_s":6.701512153554702e-16,"name":"orange block","rotation_scene_xyzw":[-0.6788756191506575,-0.19780771906781355,-0.19780771906781355,0.678875619150658],"source_digest":"459a8fb2f04c0ffe80cc468bd86160bddc7a3419f9d6a2d3ba4dcd57297876c0"},"forces":[0.0,0.0]}
```

Final observation error: `None`. Faulted current states are not replaced with stale success claims.

[All actual calls/receipts](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5112/actions.json), [full observations and conversation](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5112/session.stdout.gz), [journal](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5112/journal.jsonl.gz), [goal](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5112/goal.json).

![Seed 5112 recorded execution](https://github.com/Mapped-Assembly/FormaRust/raw/refs/heads/feat/embodied-p5-benchmark/evidence/embodied-p5/live/5112/execution.gif)

## Recovery accounting and limitations

Every failed grasp, rejected IK query, timeout, guard fault and subsequent attempt is retained. Recovery records pair a failed command with subsequent physical action; a completed retry is not automatically successful grasp recovery. Inspect the linked transcripts and the independent task score. Seeds in the grasp-recovery category do not guarantee that the model attempts recovery.

Containment uses all eight oriented-box corners via projected extents, measured floor contact, low velocities, retained lift, released contact, tool clearance and sampled settling. TCP clearance is not whole-gripper clearance. Dense samples do not prove continuous-time contact or that a distractor never moved between samples. No artificial attachments, live pose mutation or weakened physical guards were used.

An interrupted/failed agent still gets independent evaluation and replay where evidence permits. No seeds are dropped from the twelve-seed denominator. Replay proves repeatability of the measured command stream, including failures; it does not turn a failed physical task into a success.

## Builds, reproduction and artifacts

Native/WASM builds, workspace tests/clippy and Goose tests/clippy passed. The first browser regression launch lacked installed npm dependencies; its failure log is retained. Installing the pinned dependencies restored native/WASM physical regressions. See [checks](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/checks).

Use `docs/embodied-p5-benchmark.md`. The frozen suite, approved allocation and source hashes are recorded before inference. Large uncompressed traces and downloaded mesh assets remain outside Git; compressed sanitized transcripts and all failures are published. GIFs replay actual recorded joint and free-body poses in a rendering-only model, without physics stepping or interpolation.

Machine-readable results: [summary.json](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p5-benchmark/evidence/embodied-p5/summary.json). Pricing source: https://developers.openai.com/api/docs/models/gpt-5.5 .
