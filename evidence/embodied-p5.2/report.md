# P5.2 — grasp feasibility validation

Tested implementation: `b1803f5edf3b924f053d2a56423874ae3db8a105`. **No LLM calls or API spending.**

## Acceptance finding

**Dynamic preview meaningfully predicts the eight historical payload/table guard faults on both hosts before live closure. Geometry alone is not a reliable feasibility gate.** All eight faults and all twelve reference cases remain in the denominator. The exact opening/reaching/closing proposal is evaluated separately from immediate recorded closure.

The matched-proposal experiment dispatches the exact initially solved targets through the live canonical scheduler after the query. Fault diagnostics must match exactly, excluding only the caller's request ID. An additional experiment queries before the final recorded approach rather than after positioning.

## Accuracy

Positive class = physical guard fault. Dynamic `predicted_physical_fault` is positive; `completed_candidate_closure` is negative. All other forecasts or unexecuted/timeout actuals remain unknown for this binary metric. Accuracy is among scored cases; coverage and unknowns are explicit.

| Host / comparison | TP | TN | FP | FN | Unknown | Accuracy | Coverage |
|---|---:|---:|---:|---:|---:|---:|---:|
| native / dynamic_vs_frozen_labels | 8 | 11 | 1 | 0 | 0 | 0.95 | 1.000 |
| native / dynamic_vs_same_host_continuation | 8 | 11 | 1 | 0 | 0 | 0.95 | 1.000 |
| native / geometry_warning_vs_frozen_labels | 7 | 0 | 12 | 1 | 0 | 0.35 | 1.000 |
| native / dynamic_vs_matched_proposal | 9 | 11 | 0 | 0 | 0 | 1.0 | 1.000 |
| native / dynamic_before_approach_vs_matched | 8 | 12 | 0 | 0 | 0 | 1.0 | 1.000 |
| native / gantry | 0 | 2 | 0 | 0 | 3 | 1.0 | 0.400 |
| wasm / dynamic_vs_frozen_labels | 8 | 11 | 1 | 0 | 0 | 0.95 | 1.000 |
| wasm / dynamic_vs_same_host_continuation | 9 | 11 | 0 | 0 | 0 | 1.0 | 1.000 |
| wasm / geometry_warning_vs_frozen_labels | 7 | 0 | 12 | 1 | 0 | 0.35 | 1.000 |
| wasm / dynamic_vs_matched_proposal | 9 | 11 | 0 | 0 | 0 | 1.0 | 1.000 |
| wasm / dynamic_before_approach_vs_matched | 9 | 11 | 0 | 0 | 0 | 1.0 | 1.000 |
| wasm / gantry | 0 | 2 | 0 | 0 | 3 | 1.0 | 0.400 |

`geometry_warning_vs_frozen_labels` evaluates interference as a warning proxy, not as a physical-fault certificate. `no_bilateral_contact_found` is not a safety guarantee. Counting every non-candidate geometry result as a warning flags all 20 SO-101 cases, including all 12 successful native references.

## Original configurations, per case

| Case | Native geometry | Native dynamic / actual | WASM geometry | WASM dynamic / actual | Native/WASM latency s |
|---|---|---|---|---|---:|
| failure-5101 | geometric_interference | predicted_physical_fault / faulted | geometric_interference | predicted_physical_fault / faulted | 0.4837 / 0.9679 |
| failure-5104 | geometric_interference | predicted_physical_fault / faulted | geometric_interference | predicted_physical_fault / faulted | 0.4707 / 0.9480 |
| failure-5105 | geometric_interference | predicted_physical_fault / faulted | geometric_interference | predicted_physical_fault / faulted | 0.4958 / 0.9942 |
| failure-5107 | no_bilateral_contact_found | predicted_physical_fault / faulted | no_bilateral_contact_found | predicted_physical_fault / faulted | 0.4917 / 0.8496 |
| failure-5108 | geometric_interference | predicted_physical_fault / faulted | geometric_interference | predicted_physical_fault / faulted | 0.4522 / 0.9056 |
| failure-5109 | geometric_interference | predicted_physical_fault / faulted | geometric_interference | predicted_physical_fault / faulted | 0.4609 / 0.9311 |
| failure-5110 | geometric_interference | predicted_physical_fault / faulted | geometric_interference | predicted_physical_fault / faulted | 0.5216 / 0.9026 |
| failure-5111 | geometric_interference | predicted_physical_fault / faulted | geometric_interference | predicted_physical_fault / faulted | 0.6164 / 0.9001 |
| reference-5101 | geometric_interference | completed_candidate_closure / completed | geometric_interference | completed_candidate_closure / completed | 0.5992 / 1.2865 |
| reference-5102 | geometric_interference | completed_candidate_closure / completed | geometric_interference | completed_candidate_closure / completed | 0.6100 / 1.1873 |
| reference-5103 | geometric_interference | completed_candidate_closure / completed | geometric_interference | completed_candidate_closure / completed | 0.5860 / 1.1717 |
| reference-5104 | geometric_interference | completed_candidate_closure / completed | geometric_interference | completed_candidate_closure / completed | 0.5477 / 1.1236 |
| reference-5105 | geometric_interference | completed_candidate_closure / completed | geometric_interference | completed_candidate_closure / completed | 0.5830 / 1.1758 |
| reference-5106 | geometric_interference | completed_candidate_closure / completed | geometric_interference | completed_candidate_closure / completed | 0.6806 / 1.1003 |
| reference-5107 | geometric_interference | completed_candidate_closure / completed | geometric_interference | completed_candidate_closure / completed | 0.5987 / 1.0868 |
| reference-5108 | geometric_interference | completed_candidate_closure / completed | geometric_interference | completed_candidate_closure / completed | 0.5969 / 1.0904 |
| reference-5109 | geometric_interference | completed_candidate_closure / completed | geometric_interference | completed_candidate_closure / completed | 0.6170 / 1.2081 |
| reference-5110 | geometric_interference | completed_candidate_closure / completed | geometric_interference | completed_candidate_closure / completed | 0.5976 / 1.1633 |
| reference-5111 | geometric_interference | completed_candidate_closure / completed | geometric_interference | completed_candidate_closure / completed | 0.6305 / 1.1475 |
| reference-5112 | geometric_interference | predicted_physical_fault / completed | geometric_interference | predicted_physical_fault / faulted | 0.5249 / 0.9843 |

The original native reference 5112 completes with immediate closure but is rejected by the preview's added opening/reaching/closure sequence. This is retained as a false positive against the original recording; matched-proposal execution tests the separate forecast condition. WASM 4.1.0 also faults on that original reference continuation, so native-success labels and same-host truth are both reported.

## All eight predicted payload/table faults

| Seed | Host | Pair | Depth mm | Aggregate force N | Predicted sample s |
|---|---|---|---:|---:|---:|
| failure-5101 | native | part-b76b_geom / table | 3.012608737 | 14.119233299 | 5.440000000 |
| failure-5104 | native | part-8a07_geom / table | 3.028568758 | 14.683413180 | 4.982000000 |
| failure-5105 | native | part-7818_geom / table | 3.005696722 | 11.868565968 | 5.308000000 |
| failure-5107 | native | part-91b3_geom / table | 3.022500424 | 16.137072279 | 4.402000000 |
| failure-5108 | native | part-3aab_geom / table | 3.020501525 | 16.299389166 | 4.850000000 |
| failure-5109 | native | part-7287_geom / table | 3.022936542 | 14.510081657 | 4.404000000 |
| failure-5110 | native | part-2fee_geom / table | 3.023975156 | 14.634808462 | 4.856000000 |
| failure-5111 | native | part-29de_geom / table | 3.003717720 | 22.809218337 | 4.332000000 |
| failure-5101 | wasm | part-b76b_geom / table | 3.000860601 | 13.723785742 | 5.454000000 |
| failure-5104 | wasm | part-8a07_geom / table | 3.014789874 | 14.315613825 | 4.986000000 |
| failure-5105 | wasm | part-7818_geom / table | 3.020928531 | 12.424600909 | 5.278000000 |
| failure-5107 | wasm | part-91b3_geom / table | 3.024932456 | 15.688435454 | 4.414000000 |
| failure-5108 | wasm | part-3aab_geom / table | 3.014527158 | 16.987267256 | 4.860000000 |
| failure-5109 | wasm | part-7287_geom / table | 3.018263319 | 14.257652272 | 4.408000000 |
| failure-5110 | wasm | part-2fee_geom / table | 3.020823603 | 14.101262983 | 4.864000000 |
| failure-5111 | wasm | part-29de_geom / table | 3.065834832 | 14.798244715 | 3.800000000 |

## Before-approach forecast

| Case | Native prediction / actual | WASM prediction / actual |
|---|---|---|
| approach-failure-5101 | predicted_physical_fault / faulted | predicted_physical_fault / faulted |
| approach-failure-5104 | predicted_physical_fault / faulted | predicted_physical_fault / faulted |
| approach-failure-5105 | predicted_physical_fault / faulted | predicted_physical_fault / faulted |
| approach-failure-5107 | predicted_physical_fault / faulted | predicted_physical_fault / faulted |
| approach-failure-5108 | predicted_physical_fault / faulted | predicted_physical_fault / faulted |
| approach-failure-5109 | predicted_physical_fault / faulted | predicted_physical_fault / faulted |
| approach-failure-5110 | predicted_physical_fault / faulted | predicted_physical_fault / faulted |
| approach-failure-5111 | predicted_physical_fault / faulted | predicted_physical_fault / faulted |
| approach-reference-5101 | completed_candidate_closure / completed | completed_candidate_closure / completed |
| approach-reference-5102 | completed_candidate_closure / completed | completed_candidate_closure / completed |
| approach-reference-5103 | completed_candidate_closure / completed | completed_candidate_closure / completed |
| approach-reference-5104 | completed_candidate_closure / completed | completed_candidate_closure / completed |
| approach-reference-5105 | completed_candidate_closure / completed | completed_candidate_closure / completed |
| approach-reference-5106 | completed_candidate_closure / completed | completed_candidate_closure / completed |
| approach-reference-5107 | completed_candidate_closure / completed | completed_candidate_closure / completed |
| approach-reference-5108 | completed_candidate_closure / completed | completed_candidate_closure / completed |
| approach-reference-5109 | completed_candidate_closure / completed | completed_candidate_closure / completed |
| approach-reference-5110 | completed_candidate_closure / completed | completed_candidate_closure / completed |
| approach-reference-5111 | completed_candidate_closure / completed | completed_candidate_closure / completed |
| approach-reference-5112 | completed_candidate_closure / completed | predicted_physical_fault / faulted |

## Mechanically distinct XYZ gantry

The existing XYZ-prismatic, two-sliding-jaw fixture matches its previously recorded hashes. Cases include a successful recorded grasp, exact matched closure, empty-space proposal, low-clearance proposal and unreachable pose. None changes frozen P5 fixtures or runtime robot logic.

| Case | Host | Geometry | Dynamic | Actual | Latency s |
|---|---|---|---|---|---:|
| gantry-reference | native | bilateral_geometry_candidate | completed_candidate_closure | completed | 0.1018 |
| gantry-matched-reference | native | bilateral_geometry_candidate | completed_candidate_closure | completed | 0.1115 |
| gantry-empty-space | native | geometric_interference | preview_budget_exhausted | timed_out | 1.0082 |
| gantry-low-clearance | native | geometric_interference | preview_action_not_completed | timed_out | 0.9681 |
| gantry-unreachable | native | ik_not_established | ik_not_established | not_executed | 0.0011 |
| gantry-reference | wasm | bilateral_geometry_candidate | completed_candidate_closure | completed | 0.2900 |
| gantry-matched-reference | wasm | bilateral_geometry_candidate | completed_candidate_closure | completed | 0.2992 |
| gantry-empty-space | wasm | geometric_interference | preview_budget_exhausted | timed_out | 2.3101 |
| gantry-low-clearance | wasm | geometric_interference | preview_action_not_completed | timed_out | 2.7420 |
| gantry-unreachable | wasm | ik_not_established | ik_not_established | not_executed_unknown_ik | 0.0028 |

## Latency

Wall-clock query latency includes geometric screening, dynamics and JSON transport. These are local samples, not service-level guarantees; some experiment processes ran concurrently.

```json
{
  "native-original": {
    "min_s": 0.4522019859869033,
    "median_s": 0.5845138174772728,
    "p95_s": 0.6304827859858051,
    "max_s": 0.6805851819808595
  },
  "native-matched": {
    "min_s": 0.4552653980208561,
    "median_s": 0.5913931864779443,
    "p95_s": 0.6503998330445029,
    "max_s": 0.6878448140341789
  },
  "native-approach": {
    "min_s": 0.5494262779830024,
    "median_s": 0.7534324415028095,
    "p95_s": 0.796878140012268,
    "max_s": 0.8200933840125799
  },
  "native-gantry": {
    "min_s": 0.0011175969848409295,
    "median_s": 0.11149284901330248,
    "p95_s": 1.008225861005485,
    "max_s": 1.008225861005485
  },
  "wasm-original": {
    "min_s": 0.8496433560000005,
    "median_s": 1.0885597344999987,
    "p95_s": 1.2081339189999998,
    "max_s": 1.2864981579999948
  },
  "wasm-matched": {
    "min_s": 0.8632619040000027,
    "median_s": 1.1225110200000055,
    "p95_s": 1.2620831629999958,
    "max_s": 1.2712035249999971
  },
  "wasm-approach": {
    "min_s": 1.0076601859999974,
    "median_s": 1.4401678889999965,
    "p95_s": 1.5551030889999966,
    "max_s": 1.5762445390000066
  },
  "wasm-gantry": {
    "min_s": 0.0028241909999997005,
    "median_s": 0.2992486089999998,
    "p95_s": 2.7419789469999998,
    "max_s": 2.7419789469999998
  }
}
```

## Implementation, isolation and regressions

- Shared Rust `prepare`/`screen`/`dynamic_preview`; scratch dynamics uses `Execution::fork_preview`, ordinary authorization/dispatch/advance, and the same native/browser physics step function as live execution.
- Native copies complete `mjData`; WASM uses engine-declared `mjSTATE_INTEGRATION`, because its pinned ABI lacks `mj_copyData`. Full-vector tests include nonzero velocities, activation, controls, warm start, applied forces, mocap and userdata. Plugin/history/plastic fields are included by the engine mask; custom nonzero plugin instances were not exercised.
- Geometry/FK copies now preserve integration state, including mocap and equality flags. Full pinned WASM request equality prevents altered axes/frame scope. Missing dynamic callback is explicitly unavailable, not safe.
- Repeated queries preserve native full integration state/scheduler in the real-engine unit test and browser full integration vector/snapshot/frame/observation in every case. Native recorded prefixes also preserve exact live observations/revisions and original closure receipt times/revisions.
- 20 fresh-runtime prediction pairs per host match exactly; every case repeats its forecast. Matched physical-fault diagnostics match exactly except caller request ID.
- Fixed Goose's missing `Default` implementation; tested the tool schema, host-owned epoch/revision, mandatory prior observation and read-only budget accounting.
- Added a hard 10,000-physics-step cap alongside 15 simulated seconds/750 batches; tiny-timestep tests return budget-unknown without fabricating a physical fault. No live limits changed.

Regression logs are under `checks/`; initial compile failures, test-client failures, conservative geometry outcomes, unknowns and cross-host differences are retained alongside final results.

## Limitations

- Frozen-world geometry flags all successful SO-101 references: object motion under closure is essential. Do not gate live execution solely on this heuristic.
- A completed simulated closure does not establish lift, retention, placement, real-world success or a collision-free general trajectory.
- Forecasts apply to their defined opening/reaching/closing sequence and current state; immediate closure can have a different result.
- Native 3.3.7 and WASM 4.1.0 are different pinned MuJoCo engines. Exact cross-host numerical parity is not claimed. Per-case JSON retains both measurements and host-specific outcomes.
- Local IK failures, unavailable host state-copy support, preview budget exhaustion and incomplete actions remain unknown rather than safe. No additional model inference was used to resolve them.

[Full evidence](https://github.com/Mapped-Assembly/FormaRust/tree/feat/embodied-grasp-feasibility/evidence/embodied-p5.2) · [Reproduction and semantics](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-grasp-feasibility/docs/embodied-p5.2-grasp-feasibility.md)

## Example actual prediction JSON

```json
{
  "contact_telemetry_complete": true,
  "dynamic": {
    "batches": 134,
    "dynamic_grasp_verified": false,
    "executed": false,
    "integration_state_copy": "mj_copyData",
    "limitations": [
      "conditional isolated simulation",
      "no lift or retention test",
      "not a collision-free path or real-world certificate"
    ],
    "live_state_changed": false,
    "maximum_batches": 750,
    "maximum_physics_steps": 10000,
    "maximum_simulated_seconds": 15.0,
    "path_verified": false,
    "physics_steps": 1320,
    "preview_only": true,
    "simulated_seconds": 2.63799999999971,
    "stages": [
      {
        "fault_diagnostic": null,
        "preview_time_s": 0.20199999999997775,
        "stage": "opening",
        "status": "completed",
        "target_contact_completed": false
      },
      {
        "fault_diagnostic": null,
        "preview_time_s": 0.4039999999999555,
        "stage": "reaching",
        "status": "completed",
        "target_contact_completed": false
      },
      {
        "fault_diagnostic": {
          "action_id": "close_gripper",
          "code": "penetration_limit",
          "epoch": "so101-fixture",
          "fault_revision": 2725,
          "feedback_valid": false,
          "last_valid_revision": 2724,
          "last_valid_time_s": 5.437999999999623,
          "message": "EXECUTION at runtime: Physical penetration limit exceeded",
          "penetration": {
            "known_violating_pair_count": 1,
            "limit_mm": 3.0,
            "measured_max_mm": 3.0126087372740264,
            "normal_force_semantics": "aggregate_pair_normal_force_n",
            "pair_telemetry_complete": true,
            "truncated": false,
            "violating_pairs": [
              {
                "geometry_pair": [
                  "part-b76b_geom",
                  "table"
                ],
                "normal_force_n": 14.119233298729107,
                "penetration_mm": 3.0126087372740264,
                "scoped_body_pair": [
                  "part-b76b",
                  null
                ]
              }
            ],
            "withheld_pair_count": 0
          },
          "request_id": "preview-2",
          "sample_time_s": 5.439999999999623,
          "source": "rejected_physics_sample",
          "version": 1
        },
        "preview_time_s": 2.63799999999971,
        "stage": "closing",
        "status": "faulted",
        "target_contact_completed": false
      }
    ],
    "status": "predicted_physical_fault"
  },
  "dynamic_grasp_verified": false,
  "epoch": "so101-fixture",
  "executed": false,
  "first_bilateral_fraction": null,
  "first_excess": {
    "distance_m": -0.003204808168350122,
    "geometry_pair": [
      "fixture_geom_43",
      "part-b76b_geom"
    ],
    "geometry_pair_withheld": false,
    "penetration_mm": 3.204808168350122,
    "sample_index": 148
  },
  "first_robot_interference": null,
  "ik": {
    "direction_error": 0.0,
    "executed": false,
    "path_verified": false,
    "position_error_m": 0.0,
    "reachable": true,
    "targets": {
      "elbow_flex": 21.187930367963922,
      "shoulder_lift": -3.222220660085462,
      "shoulder_pan": -8.844636648385043,
      "wrist_flex": 72.0743870478703,
      "wrist_roll": 86.76622665409418
    }
  },
  "last_sample_sides": [
    false,
    true
  ],
  "limitations": [
    "object poses frozen",
    "no dynamics or force prediction",
    "no approach trajectory validation",
    "first bilateral overlap is a candidate, not a stable grasp"
  ],
  "maximum_sampled_penetration_mm": 3.204808168350122,
  "maximum_samples": 181,
  "object_environment_overlap_mm": 0.06120156801461482,
  "open_pose_target_overlap": false,
  "path_verified": false,
  "penetration_limit_mm": 3.0,
  "runtime_revision": 1402,
  "samples": 149,
  "sampling": "frozen_world_kinematic_closure",
  "sides_seen": [
    false,
    true
  ],
  "status": "geometric_interference"
}
```

## Verified regression totals

**72 workspace tests, 2 native engine-state tests, 8 Goose tests and 77 Python regressions passed.** Workspace/native/Goose clippy and formatting passed; native and WASM builds, native/WASM physical regressions, browser integration-state tests, npm package-content smoke test, and P5 evaluator/spending-control regressions passed. The browser helper is included in the packed package and the new query has TypeScript declarations.
