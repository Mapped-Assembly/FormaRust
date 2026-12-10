# P5.1 — preserved guard failures and scoped diagnostics

Tested source: `133abe4af90ae29a4733cddfcd3e1320fd99dd8d`. **No LLM/provider requests.** PR remains draft.

Tested-source GitHub CI passed: **Rust core validation**, **native/WASM physics**, and **installed OpenForma authoring + cross-repository browser acceptance**. See `ci-tested-source.json` for immutable run URLs and SHA.

## Results

- Native: **12/12 baseline sessions reproduced**, including the existing success and all **8/8 original penetration faults**.
- Fault receipts retain their original times and revisions exactly; all old output fields match baseline replay tolerances (relative 1e-9, absolute 1e-8).
- Each fault reports geometry pair, measured penetration, unchanged **3 mm** limit, aggregate pair normal force, request/action ID, rejected-sample timestamp and last-valid timestamp/revision.
- WASM: **8/8 diagnostic schema/identity/terminal checks pass**. All eight baseline WASM receipts, fault times and final physical frames match P5 **exactly**.
- **Exact native/WASM numerical parity does not pass**: native MuJoCo is 3.3.7; the existing browser pin is 4.1.0. The original failed strict comparison is retained under `wasm-parity/`. No engine pin, fixture, physical limit or controller changed.

## Corrections

Shared scoped body projection now uses compiled geometry/body mappings on both hosts. Unauthorized bodies remain null. WASM fault snapshots and receipts project diagnostics and omit stale feedback. Native cancel returns the actual terminal status. Incomplete/missing/negative/nonfinite pair force is unknown (null), not fabricated zero. Formatting corrected.

## Per-seed native diagnostics

| Seed | Pair | Depth mm | Force N | Rejected sample s | Last valid s | Action/request |
|---|---|---:|---:|---:|---:|---|
| 5101 | part-b76b_geom / table | 3.029927663 | 14.191387287 | 5.038000 | 5.036000 | close_gripper / agent-3 |
| 5104 | part-8a07_geom / table | 3.012349790 | 14.615752606 | 4.578000 | 4.576000 | close_gripper / agent-3 |
| 5105 | part-7818_geom / table | 3.015945226 | 11.637317082 | 4.924000 | 4.922000 | close_gripper / agent-3 |
| 5107 | part-91b3_geom / table | 3.035882093 | 16.071634823 | 4.000000 | 3.998000 | close_gripper / agent-4 |
| 5108 | part-3aab_geom / table | 3.022023180 | 16.919446344 | 4.446000 | 4.444000 | close_gripper / agent-3 |
| 5109 | part-7287_geom / table | 3.000729165 | 14.407176414 | 4.000000 | 3.998000 | close_gripper / agent-3 |
| 5110 | part-2fee_geom / table | 3.015489898 | 14.610454283 | 4.452000 | 4.450000 | close_gripper / agent-3 |
| 5111 | part-29de_geom / table | 3.023586914 | 24.532176999 | 4.108000 | 4.106000 | close_gripper / agent-3 |

Seeds 5102, 5103, 5106 and 5112 also replayed unchanged. Their original token/protocol outcomes are not reclassified.

## Native/WASM differences (retained, not hidden)

| Seed | WASM minus native fault time s | Depth mm | Force N |
|---|---:|---:|---:|
| 5101 | 0.016000 | 0.008805088 | -0.326120546 |
| 5104 | 0.006000 | 0.024355468 | -0.229487851 |
| 5105 | -0.042000 | -0.003386735 | 0.097860001 |
| 5107 | -0.010000 | -0.023162099 | 0.249260192 |
| 5108 | 0.008000 | -0.003001912 | 0.541118656 |
| 5109 | 0.006000 | 0.010591047 | -0.343327842 |
| 5110 | 0.008000 | -0.005807615 | -0.568565478 |
| 5111 | -0.742000 | -0.018577337 | -14.214296661 |

## Regressions

Passed: workspace format, **67 workspace tests** and clippy; native-feature compile/test command (0 service Rust unit tests), clippy/build; Goose format, **6 tests** and clippy; WASM release build; pinned browser dependency installation; existing native/WASM physical regressions; **77 Python HTTP/client/installed-authoring tests**.

Seven diagnostic core tests cover terminal enforcement, exact-limit acceptance, missing pair/max/force telemetry, joint-unit diagnostics, clock errors, authorized bodies, scope filtering, bounded/truncated output, and preservation of last-valid feedback. Real native and WASM scope-negative replays withhold the table geometry using a separate authorization request and verify the offending pair is withheld; baseline files remain untouched. Existing P5 spending-control tests and evaluator positive/adversarial-negative tests also pass without inference.

Python result: `Ran 77 tests in 70.843s  OK`.

Initial formatting failure, an intermediate test syntax error, missing local authoring dependencies, and strict cross-engine comparison failures are retained. Dependency failures were repaired with the CI-pinned packages before rerunning.

## Actual diagnostic JSON

### Seed 5101

```json
{
  "action_id": "close_gripper",
  "code": "penetration_limit",
  "epoch": "so101-fixture",
  "fault_revision": 2522,
  "feedback_valid": false,
  "last_valid_revision": 2521,
  "last_valid_time_s": 5.035999999999667,
  "message": "EXECUTION at runtime: Physical penetration limit exceeded",
  "penetration": {
    "known_violating_pair_count": 1,
    "limit_mm": 3.0,
    "measured_max_mm": 3.0299276627836353,
    "normal_force_semantics": "aggregate_pair_normal_force_n",
    "pair_telemetry_complete": true,
    "truncated": false,
    "violating_pairs": [
      {
        "geometry_pair": [
          "part-b76b_geom",
          "table"
        ],
        "normal_force_n": 14.191387287458998,
        "penetration_mm": 3.0299276627836353,
        "scoped_body_pair": [
          "part-b76b",
          null
        ]
      }
    ],
    "withheld_pair_count": 0
  },
  "request_id": "agent-3",
  "sample_time_s": 5.037999999999667,
  "source": "rejected_physics_sample",
  "version": 1
}
```

### Seed 5104

```json
{
  "action_id": "close_gripper",
  "code": "penetration_limit",
  "epoch": "so101-fixture",
  "fault_revision": 2292,
  "feedback_valid": false,
  "last_valid_revision": 2291,
  "last_valid_time_s": 4.575999999999718,
  "message": "EXECUTION at runtime: Physical penetration limit exceeded",
  "penetration": {
    "known_violating_pair_count": 1,
    "limit_mm": 3.0,
    "measured_max_mm": 3.0123497901018843,
    "normal_force_semantics": "aggregate_pair_normal_force_n",
    "pair_telemetry_complete": true,
    "truncated": false,
    "violating_pairs": [
      {
        "geometry_pair": [
          "part-8a07_geom",
          "table"
        ],
        "normal_force_n": 14.615752606483655,
        "penetration_mm": 3.0123497901018843,
        "scoped_body_pair": [
          "part-8a07",
          null
        ]
      }
    ],
    "withheld_pair_count": 0
  },
  "request_id": "agent-3",
  "sample_time_s": 4.577999999999718,
  "source": "rejected_physics_sample",
  "version": 1
}
```

### Seed 5105

```json
{
  "action_id": "close_gripper",
  "code": "penetration_limit",
  "epoch": "so101-fixture",
  "fault_revision": 2465,
  "feedback_valid": false,
  "last_valid_revision": 2464,
  "last_valid_time_s": 4.92199999999968,
  "message": "EXECUTION at runtime: Physical penetration limit exceeded",
  "penetration": {
    "known_violating_pair_count": 1,
    "limit_mm": 3.0,
    "measured_max_mm": 3.0159452260924495,
    "normal_force_semantics": "aggregate_pair_normal_force_n",
    "pair_telemetry_complete": true,
    "truncated": false,
    "violating_pairs": [
      {
        "geometry_pair": [
          "part-7818_geom",
          "table"
        ],
        "normal_force_n": 11.637317081508272,
        "penetration_mm": 3.0159452260924495,
        "scoped_body_pair": [
          "part-7818",
          null
        ]
      }
    ],
    "withheld_pair_count": 0
  },
  "request_id": "agent-3",
  "sample_time_s": 4.92399999999968,
  "source": "rejected_physics_sample",
  "version": 1
}
```

### Seed 5107

```json
{
  "action_id": "close_gripper",
  "code": "penetration_limit",
  "epoch": "so101-fixture",
  "fault_revision": 2003,
  "feedback_valid": false,
  "last_valid_revision": 2002,
  "last_valid_time_s": 3.9979999999997813,
  "message": "EXECUTION at runtime: Physical penetration limit exceeded",
  "penetration": {
    "known_violating_pair_count": 1,
    "limit_mm": 3.0,
    "measured_max_mm": 3.0358820932407435,
    "normal_force_semantics": "aggregate_pair_normal_force_n",
    "pair_telemetry_complete": true,
    "truncated": false,
    "violating_pairs": [
      {
        "geometry_pair": [
          "part-91b3_geom",
          "table"
        ],
        "normal_force_n": 16.071634823441556,
        "penetration_mm": 3.0358820932407435,
        "scoped_body_pair": [
          "part-91b3",
          null
        ]
      }
    ],
    "withheld_pair_count": 0
  },
  "request_id": "agent-4",
  "sample_time_s": 3.999999999999781,
  "source": "rejected_physics_sample",
  "version": 1
}
```

### Seed 5108

```json
{
  "action_id": "close_gripper",
  "code": "penetration_limit",
  "epoch": "so101-fixture",
  "fault_revision": 2226,
  "feedback_valid": false,
  "last_valid_revision": 2225,
  "last_valid_time_s": 4.443999999999733,
  "message": "EXECUTION at runtime: Physical penetration limit exceeded",
  "penetration": {
    "known_violating_pair_count": 1,
    "limit_mm": 3.0,
    "measured_max_mm": 3.022023180010037,
    "normal_force_semantics": "aggregate_pair_normal_force_n",
    "pair_telemetry_complete": true,
    "truncated": false,
    "violating_pairs": [
      {
        "geometry_pair": [
          "part-3aab_geom",
          "table"
        ],
        "normal_force_n": 16.91944634380112,
        "penetration_mm": 3.022023180010037,
        "scoped_body_pair": [
          "part-3aab",
          null
        ]
      }
    ],
    "withheld_pair_count": 0
  },
  "request_id": "agent-3",
  "sample_time_s": 4.445999999999732,
  "source": "rejected_physics_sample",
  "version": 1
}
```

### Seed 5109

```json
{
  "action_id": "close_gripper",
  "code": "penetration_limit",
  "epoch": "so101-fixture",
  "fault_revision": 2003,
  "feedback_valid": false,
  "last_valid_revision": 2002,
  "last_valid_time_s": 3.9979999999997813,
  "message": "EXECUTION at runtime: Physical penetration limit exceeded",
  "penetration": {
    "known_violating_pair_count": 1,
    "limit_mm": 3.0,
    "measured_max_mm": 3.0007291645672876,
    "normal_force_semantics": "aggregate_pair_normal_force_n",
    "pair_telemetry_complete": true,
    "truncated": false,
    "violating_pairs": [
      {
        "geometry_pair": [
          "part-7287_geom",
          "table"
        ],
        "normal_force_n": 14.407176414162858,
        "penetration_mm": 3.0007291645672876,
        "scoped_body_pair": [
          "part-7287",
          null
        ]
      }
    ],
    "withheld_pair_count": 0
  },
  "request_id": "agent-3",
  "sample_time_s": 3.999999999999781,
  "source": "rejected_physics_sample",
  "version": 1
}
```

### Seed 5110

```json
{
  "action_id": "close_gripper",
  "code": "penetration_limit",
  "epoch": "so101-fixture",
  "fault_revision": 2229,
  "feedback_valid": false,
  "last_valid_revision": 2228,
  "last_valid_time_s": 4.449999999999732,
  "message": "EXECUTION at runtime: Physical penetration limit exceeded",
  "penetration": {
    "known_violating_pair_count": 1,
    "limit_mm": 3.0,
    "measured_max_mm": 3.0154898978820097,
    "normal_force_semantics": "aggregate_pair_normal_force_n",
    "pair_telemetry_complete": true,
    "truncated": false,
    "violating_pairs": [
      {
        "geometry_pair": [
          "part-2fee_geom",
          "table"
        ],
        "normal_force_n": 14.610454282834134,
        "penetration_mm": 3.0154898978820097,
        "scoped_body_pair": [
          "part-2fee",
          null
        ]
      }
    ],
    "withheld_pair_count": 0
  },
  "request_id": "agent-3",
  "sample_time_s": 4.451999999999732,
  "source": "rejected_physics_sample",
  "version": 1
}
```

### Seed 5111

```json
{
  "action_id": "close_gripper",
  "code": "penetration_limit",
  "epoch": "so101-fixture",
  "fault_revision": 2057,
  "feedback_valid": false,
  "last_valid_revision": 2056,
  "last_valid_time_s": 4.10599999999977,
  "message": "EXECUTION at runtime: Physical penetration limit exceeded",
  "penetration": {
    "known_violating_pair_count": 1,
    "limit_mm": 3.0,
    "measured_max_mm": 3.023586914340848,
    "normal_force_semantics": "aggregate_pair_normal_force_n",
    "pair_telemetry_complete": true,
    "truncated": false,
    "violating_pairs": [
      {
        "geometry_pair": [
          "part-29de_geom",
          "table"
        ],
        "normal_force_n": 24.5321769987241,
        "penetration_mm": 3.023586914340848,
        "scoped_body_pair": [
          "part-29de",
          null
        ]
      }
    ],
    "withheld_pair_count": 0
  },
  "request_id": "agent-3",
  "sample_time_s": 4.10799999999977,
  "source": "rejected_physics_sample",
  "version": 1
}
```

## Remaining limitations

- Numeric cross-engine parity remains unestablished with the existing different MuJoCo versions; the largest observed timestamp delta is seed 5111, -0.742 s. Both hosts retain their own pre-P5.1 behavior.
- Force is aggregate normal force for the geometry pair, not solely the deepest individual contact. Missing telemetry cannot reconstruct an offending pair.
- Diagnostic lists are bounded to 32 pairs; scoped callers cannot see unauthorized pair/body identities. Count and truncation metadata remain visible.
- These are recorded-command and deterministic regression checks, not a new autonomous success benchmark. No paid inference was run.

[Evidence directory](https://github.com/Mapped-Assembly/FormaRust/tree/feat/embodied-grasp-diagnostics/evidence/embodied-p5.1) · [Reproduction](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-grasp-diagnostics/docs/embodied-p5.1-grasp-diagnostics.md)
