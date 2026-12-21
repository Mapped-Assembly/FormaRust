# PR #57 — physical manipulation validation

Tested final source: `1b14c995845849072d55e5c1feaea78874ae5d1c`. Epic #52. **PR remains draft; no LLM inference.**

Final physical suite: **7/7 full manipulation passes**. All 32 historical attempts retained: 27 reference passes (26 include independent settling validation), 5 failures; two penetration-guard faults in earlier gantry experiments.

## Architecture and implemented corrections

Preserved implicit MuJoCo asset identities during verified VFS rewriting. Generic gripper position actions now discover contacting objects through two disjoint jaw groups; the same candidate must satisfy positive side forces throughout the canonical dwell. Bounded revision-checked waiting holds actuator commands and uses the shared validated physics step. Native and WASM use the same scoped IK, scheduler, contact completion and measured velocity projection. The runtime contains no pick-and-place sequence.

## All physical attempts

| Attempt | Host | Reference | Full settle validation | Max Cartesian error mm | Guard faults |
|---|---|---|---|---:|---:|
| asset-name-fix/trial.json | native | PASS | not established | 0.6148652601648045 | 0 |
| dynamic-candidates/trial.json | native | PASS | PASS | 0.6148652601648045 | 0 |
| dynamic-candidates-before-scope-parity/trial.json | native | PASS | PASS | 0.6148652601648045 | 0 |
| final/gantry-final-native.json | native | PASS | PASS | 0.40059461455169143 | 0 |
| final/gantry-wasm.json | wasm | PASS | PASS | 0.40059461455169143 | 0 |
| final/generic-native.json | native | PASS | PASS | 0.6148652601648045 | 0 |
| final/so101-wasm.json | wasm | PASS | PASS | 0.61597938886591 | 0 |
| final/variant-a-native.json | native | PASS | PASS | 0.5821855061684872 | 0 |
| final/variant-b-native.json | native | PASS | PASS | 0.6206577266011343 | 0 |
| generic/trial.json | native | PASS | PASS | 0.6148652601648045 | 0 |
| initial/trial.json | native | FAIL | not established | unknown | 0 |
| parity/gantry-native.json | native | FAIL | not established | 0.4005946145956424 | 1 |
| parity/gantry-wasm.json | wasm | PASS | PASS | 0.4005946145956424 | 0 |
| parity/so101-wasm.json | wasm | PASS | PASS | 0.61597938886591 | 0 |
| parity-attempt-1/gantry-native.json | native | FAIL | not established | 0.40059460350101717 | 1 |
| parity-attempt-1/gantry-wasm.json | wasm | PASS | PASS | 0.40059460350101717 | 0 |
| parity-attempt-1/so101-wasm.json | wasm | FAIL | not established | unknown | 0 |
| trials/gantry.json | native | FAIL | not established | unknown | 0 |
| trials/variant-a.json | native | PASS | PASS | 0.5821855062825009 | 0 |
| trials/variant-b.json | native | PASS | PASS | 0.6206577266011343 | 0 |
| validated-before-schema-check/gantry-final-native.json | native | PASS | PASS | 0.40059461455169143 | 0 |
| validated-before-schema-check/gantry-wasm.json | wasm | PASS | PASS | 0.40059461455169143 | 0 |
| validated-before-schema-check/generic-native.json | native | PASS | PASS | 0.6148652601648045 | 0 |
| validated-before-schema-check/so101-wasm.json | wasm | PASS | PASS | 0.61597938886591 | 0 |
| validated-before-schema-check/variant-a-native.json | native | PASS | PASS | 0.5821855061684872 | 0 |
| validated-before-schema-check/variant-b-native.json | native | PASS | PASS | 0.6206577266011343 | 0 |
| validated-before-scope-parity/gantry-final-native.json | native | PASS | PASS | 0.40059461455169143 | 0 |
| validated-before-scope-parity/gantry-wasm.json | wasm | PASS | PASS | 0.40059461455169143 | 0 |
| validated-before-scope-parity/generic-native.json | native | PASS | PASS | 0.6148652601648045 | 0 |
| validated-before-scope-parity/so101-wasm.json | wasm | PASS | PASS | 0.61597938886591 | 0 |
| validated-before-scope-parity/variant-a-native.json | native | PASS | PASS | 0.5821855061684872 | 0 |
| validated-before-scope-parity/variant-b-native.json | native | PASS | PASS | 0.6206577266011343 | 0 |

### asset-name-fix/trial.json

Initial object: `[0.22, 0.015, -0.025]` m; final: `[0.19744417657255275, 0.014938798431985385, 0.10344858684279618]` m. Last validated state (not asserted current after a fault): `[0.19744417657255275, 0.014938798431985385, 0.10344858684279618]` m.

Target: `[0.2, 0.0005, 0.1]` m; horizontal error: `0.004292433412948312` m. Maximum observed lift: `0.054540829493445075` m; retention dwell: `None` s; settling dwell: `None` s.

Side-force ranges: `None` N (includes released zero). Recorded observations: 27; simulation time: 14.030000000001355 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[10.0,10.0,10.0],"rejected":true},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":0.00015917621818307292,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.0002553166310786211,"measured_direction_error":0.0007104145528434117,"rejected":false},{"target":[0.22,0.015,-0.025],"reachable":true,"residual_m":9.874970523229273e-07,"rejected":false},{"target":[0.22,0.015,-0.025],"measured_error_m":0.0001481924197514621,"measured_direction_error":0.0007128627883687445,"rejected":false},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":0.0004875056887982008,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.0006148652601648044,"measured_direction_error":0.0007651683697996862,"rejected":false},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":0.00021678518907655318,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.00032203037408960516,"measured_direction_error":0.0008048730553837325,"rejected":false},{"target":[0.2,0.015,0.1],"reachable":true,"residual_m":0.00048306708378075377,"rejected":false},{"target":[0.2,0.015,0.1],"measured_error_m":0.0003686649952102743,"measured_direction_error":0.0007743695043737945,"rejected":false},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":0.00047482447656012415,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.0006005280958617568,"measured_direction_error":0.0007177494036741395,"rejected":false}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"ref-3","epoch":"so101-fixture","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-3","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":{"action_id":"open_gripper","dwell_s":0.20000000000000015,"status":"completed","time_s":0.20200000000000015}},{"action":{"request_id":"ref-13","epoch":"so101-fixture","expected_revision":1492,"action_id":"close_on_cube","parameters":{}},"receipt":{"action_id":"close_on_cube","error":null,"feedback_valid":true,"request_id":"ref-13","runtime_revision":2853,"status":"completed","time_s":5.6979999999995945},"completion":{"action_id":"close_on_cube","dwell_s":0.19999999999997797,"status":"completed","time_s":5.6979999999995945}},{"action":{"request_id":"ref-27","epoch":"so101-fixture","expected_revision":5055,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-27","runtime_revision":6416,"status":"completed","time_s":12.81600000000095},"completion":{"action_id":"open_gripper","dwell_s":0.2000000000000668,"status":"completed","time_s":12.81600000000095}}]
```

Guard faults: `[]`. Failure: none.

Independent final checks: `{'lifted': True, 'positioned': True, 'resting_height': True, 'released': False, 'linear_speed': False, 'angular_speed': False, 'settling_dwell': False}`.

Final object speed: linear `None` m/s; angular `None` rad/s.

Full raw commands, receipts and measured samples: [traces/asset-name-fix--trial.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/asset-name-fix--trial.json.gz).

### dynamic-candidates/trial.json

Initial object: `[0.22, 0.015, -0.025]` m; final: `[0.19744482393402638, 0.01493879843198536, 0.10344820957233483]` m. Last validated state (not asserted current after a fault): `[0.19744482393402638, 0.01493879843198536, 0.10344820957233483]` m.

Target: `[0.2, 0.0005, 0.1]` m; horizontal error: `0.004291744864605308` m. Maximum observed lift: `0.054539494999582855` m; retention dwell: `0.5` s; settling dwell: `0.5000000000000001` s.

Side-force ranges: `[[0.0, 39.296060929653606], [0.0, 42.035572047042]]` N (includes released zero). Recorded observations: 788; simulation time: 15.030000000001689 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[10.0,10.0,10.0],"rejected":true},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":0.00015917621818307292,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.0002553166310786211,"measured_direction_error":0.0007104145528434117,"rejected":false},{"target":[0.22,0.07,-0.025],"rejected":true},{"target":[0.22,0.015,-0.025],"reachable":true,"residual_m":9.874970523229273e-07,"rejected":false},{"target":[0.22,0.015,-0.025],"measured_error_m":0.0001481924197514621,"measured_direction_error":0.0007128627883687445,"rejected":false},{"target":[0.22,0.015,-0.025],"rejected":true},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":0.0004875056887982008,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.0006148652601648044,"measured_direction_error":0.0007651683697996862,"rejected":false},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":0.0002167857712305106,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.0003220308684429313,"measured_direction_error":0.0008048728266531659,"rejected":false},{"target":[0.2,0.07,0.1],"rejected":true},{"target":[0.2,0.015,0.1],"reachable":true,"residual_m":0.00048306707991501585,"rejected":false},{"target":[0.2,0.015,0.1],"measured_error_m":0.00036708130634965653,"measured_direction_error":0.0007847257833440044,"rejected":false},{"target":[0.2,0.015,0.1],"rejected":true},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":0.00047482463491735577,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.0006005282530964912,"measured_direction_error":0.0007177493976851188,"rejected":false}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"ref-9","epoch":"so101-fixture","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-9","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.20000000000000015,"status":"completed","time_s":0.20200000000000015}},{"action":{"request_id":"ref-27","epoch":"so101-fixture","expected_revision":1492,"action_id":"close_gripper","parameters":{"position":0.0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"ref-27","runtime_revision":2853,"status":"completed","time_s":5.6979999999995945},"completion":{"action_id":"close_gripper","contact_object":"task_cube","dwell_s":0.19999999999997797,"status":"completed","time_s":5.6979999999995945}},{"action":{"request_id":"ref-63","epoch":"so101-fixture","expected_revision":5305,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-63","runtime_revision":6666,"status":"completed","time_s":13.316000000001116},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":13.316000000001116}}]
```

Guard faults: `[]`. Failure: none.

Independent final checks: `{'lifted': True, 'positioned': True, 'resting_height': True, 'released': True, 'linear_speed': True, 'angular_speed': True, 'settling_dwell': True}`.

Final object speed: linear `2.4474627017124673e-16` m/s; angular `1.5327692594442073e-15` rad/s.

Full raw commands, receipts and measured samples: [traces/dynamic-candidates--trial.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/dynamic-candidates--trial.json.gz).

### dynamic-candidates-before-scope-parity/trial.json

Initial object: `[0.22, 0.015, -0.025]` m; final: `[0.19744482393402638, 0.01493879843198536, 0.10344820957233483]` m. Last validated state (not asserted current after a fault): `[0.19744482393402638, 0.01493879843198536, 0.10344820957233483]` m.

Target: `[0.2, 0.0005, 0.1]` m; horizontal error: `0.004291744864605308` m. Maximum observed lift: `0.054539494999582855` m; retention dwell: `0.5` s; settling dwell: `0.5000000000000001` s.

Side-force ranges: `[[0.0, 39.296060929653606], [0.0, 42.035572047042]]` N (includes released zero). Recorded observations: 788; simulation time: 15.030000000001689 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[10.0,10.0,10.0],"rejected":true},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":0.00015917621818307292,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.0002553166310786211,"measured_direction_error":0.0007104145528434117,"rejected":false},{"target":[0.22,0.07,-0.025],"rejected":true},{"target":[0.22,0.015,-0.025],"reachable":true,"residual_m":9.874970523229273e-07,"rejected":false},{"target":[0.22,0.015,-0.025],"measured_error_m":0.0001481924197514621,"measured_direction_error":0.0007128627883687445,"rejected":false},{"target":[0.22,0.015,-0.025],"rejected":true},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":0.0004875056887982008,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.0006148652601648044,"measured_direction_error":0.0007651683697996862,"rejected":false},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":0.0002167857712305106,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.0003220308684429313,"measured_direction_error":0.0008048728266531659,"rejected":false},{"target":[0.2,0.07,0.1],"rejected":true},{"target":[0.2,0.015,0.1],"reachable":true,"residual_m":0.00048306707991501585,"rejected":false},{"target":[0.2,0.015,0.1],"measured_error_m":0.00036708130634965653,"measured_direction_error":0.0007847257833440044,"rejected":false},{"target":[0.2,0.015,0.1],"rejected":true},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":0.00047482463491735577,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.0006005282530964912,"measured_direction_error":0.0007177493976851188,"rejected":false}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"ref-9","epoch":"so101-fixture","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-9","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.20000000000000015,"status":"completed","time_s":0.20200000000000015}},{"action":{"request_id":"ref-27","epoch":"so101-fixture","expected_revision":1492,"action_id":"close_gripper","parameters":{"position":0.0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"ref-27","runtime_revision":2853,"status":"completed","time_s":5.6979999999995945},"completion":{"action_id":"close_gripper","contact_object":"task_cube","dwell_s":0.19999999999997797,"status":"completed","time_s":5.6979999999995945}},{"action":{"request_id":"ref-63","epoch":"so101-fixture","expected_revision":5305,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-63","runtime_revision":6666,"status":"completed","time_s":13.316000000001116},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":13.316000000001116}}]
```

Guard faults: `[]`. Failure: none.

Independent final checks: `{'lifted': True, 'positioned': True, 'resting_height': True, 'released': True, 'linear_speed': True, 'angular_speed': True, 'settling_dwell': True}`.

Final object speed: linear `2.4474627017124673e-16` m/s; angular `1.5327692594442073e-15` rad/s.

Full raw commands, receipts and measured samples: [traces/dynamic-candidates-before-scope-parity--trial.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/dynamic-candidates-before-scope-parity--trial.json.gz).

### final/gantry-final-native.json

Initial object: `[0.22, 0.015, -0.025]` m; final: `[0.19999021991649737, 0.014960113852889036, 0.10000169461545888]` m. Last validated state (not asserted current after a fault): `[0.19999021991649737, 0.014960113852889036, 0.10000169461545888]` m.

Target: `[0.2, 0.0005, 0.1]` m; horizontal error: `9.925812554748127e-06` m. Maximum observed lift: `0.05276084197218382` m; retention dwell: `0.5` s; settling dwell: `0.5000000000000001` s.

Side-force ranges: `[[0.0, 5.231157841012776], [0.0, 5.249824497044266]]` N (includes released zero). Recorded observations: 821; simulation time: 15.660000000001899 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[10.0,10.0,10.0],"rejected":true},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":1.143935658066018e-08,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.000392394451805716,"measured_direction_error":2.220446049250313e-16,"rejected":false},{"target":[0.22,0.07,-0.025],"rejected":true},{"target":[0.22,0.015,-0.025],"reachable":true,"residual_m":1.860758694002851e-08,"rejected":false},{"target":[0.22,0.015,-0.025],"measured_error_m":0.0003923799637190282,"measured_direction_error":2.220446049250313e-16,"rejected":false},{"target":[0.22,0.015,-0.025],"rejected":true},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":1.9392361993997298e-08,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.00040059461455169143,"measured_direction_error":2.220446049250313e-16,"rejected":false},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":5.063615852725044e-09,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.00040057501601006086,"measured_direction_error":2.220446049250313e-16,"rejected":false},{"target":[0.2,0.07,0.1],"rejected":true},{"target":[0.2,0.015,0.1],"reachable":true,"residual_m":1.859940638310195e-08,"rejected":false},{"target":[0.2,0.015,0.1],"measured_error_m":0.0003904797330175954,"measured_direction_error":2.220446049250313e-16,"rejected":false},{"target":[0.2,0.015,0.1],"rejected":true},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":1.9392362007875086e-08,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.0003924196598907165,"measured_direction_error":2.220446049250313e-16,"rejected":false}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"ref-9","epoch":"gantry","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-9","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.20000000000000015,"status":"completed","time_s":0.20200000000000015}},{"action":{"request_id":"ref-27","epoch":"gantry","expected_revision":2244,"action_id":"close_gripper","parameters":{"position":0.0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"ref-27","runtime_revision":2762,"status":"completed","time_s":5.5159999999996145},"completion":{"action_id":"close_gripper","contact_object":"payload","dwell_s":0.19999999999997797,"status":"completed","time_s":5.5159999999996145}},{"action":{"request_id":"ref-63","epoch":"gantry","expected_revision":6269,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-63","runtime_revision":6787,"status":"completed","time_s":13.558000000001197},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":13.558000000001197}}]
```

Guard faults: `[]`. Failure: none.

Independent final checks: `{'lifted': True, 'positioned': True, 'resting_height': True, 'released': True, 'linear_speed': True, 'angular_speed': True, 'settling_dwell': True}`.

Final object speed: linear `2.582680999068948e-16` m/s; angular `4.8734135942657e-16` rad/s.

Full raw commands, receipts and measured samples: [traces/final--gantry-final-native.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/final--gantry-final-native.json.gz).

### final/gantry-wasm.json

Initial object: `[0.22, 0.015, -0.025]` m; final: `[0.19999999980099684, 0.01496011385288903, 0.10000047041629614]` m. Last validated state (not asserted current after a fault): `[0.19999999980099684, 0.01496011385288903, 0.10000047041629614]` m.

Target: `[0.2, 0.0005, 0.1]` m; horizontal error: `4.704163382316474e-07` m. Maximum observed lift: `0.052513618077302676` m; retention dwell: `None` s; settling dwell: `0.5000000000000001` s.

Side-force ranges: `[[0, 5.000000020004925], [0, 5.0000000209500275]]` N (includes released zero). Recorded observations: 46; simulation time: 15.660000000001899 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":1.143935658066018e-08,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.000392394451805716},{"target":[0.22,0.015,-0.025],"reachable":true,"residual_m":1.860758694002851e-08,"rejected":false},{"target":[0.22,0.015,-0.025],"measured_error_m":0.0003923799637190282},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":1.9392361993997298e-08,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.00040059461455169143},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":5.063615852725044e-09,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.0004005750160695928},{"target":[0.2,0.015,0.1],"reachable":true,"residual_m":1.859940638310195e-08,"rejected":false},{"target":[0.2,0.015,0.1],"measured_error_m":0.0003902380905702451},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":1.9392362007875086e-08,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.0003924196598907165}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"wasm-0","epoch":"gantry","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"wasm-0","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":null},{"action":{"request_id":"wasm-3","epoch":"gantry","expected_revision":2244,"action_id":"close_gripper","parameters":{"position":0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"wasm-3","runtime_revision":2762,"status":"completed","time_s":5.5159999999996145},"completion":null},{"action":{"request_id":"wasm-7","epoch":"gantry","expected_revision":6269,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"wasm-7","runtime_revision":6787,"status":"completed","time_s":13.558000000001197},"completion":null}]
```

Guard faults: `[]`. Failure: none.

Independent final checks: `{'lifted': True, 'positioned': True, 'resting_height': True, 'released': True, 'linear_speed': True, 'angular_speed': True, 'settling_dwell': True}`.

Final object speed: linear `1.4319930746678422e-10` m/s; angular `1.292986328605434e-08` rad/s.

Full raw commands, receipts and measured samples: [traces/final--gantry-wasm.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/final--gantry-wasm.json.gz).

### final/generic-native.json

Initial object: `[0.22, 0.015, -0.025]` m; final: `[0.1974448239338465, 0.014938798431985369, 0.10344820957255835]` m. Last validated state (not asserted current after a fault): `[0.1974448239338465, 0.014938798431985369, 0.10344820957255835]` m.

Target: `[0.2, 0.0005, 0.1]` m; horizontal error: `0.004291744864891989` m. Maximum observed lift: `0.054539494999582855` m; retention dwell: `0.5` s; settling dwell: `0.5000000000000001` s.

Side-force ranges: `[[0.0, 39.296060929653606], [0.0, 42.035572047042]]` N (includes released zero). Recorded observations: 788; simulation time: 15.030000000001689 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[10.0,10.0,10.0],"rejected":true},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":0.00015917621818307292,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.0002553166310786211,"measured_direction_error":0.0007104145528434117,"rejected":false},{"target":[0.22,0.07,-0.025],"rejected":true},{"target":[0.22,0.015,-0.025],"reachable":true,"residual_m":9.874970523229273e-07,"rejected":false},{"target":[0.22,0.015,-0.025],"measured_error_m":0.0001481924197514621,"measured_direction_error":0.0007128627883687445,"rejected":false},{"target":[0.22,0.015,-0.025],"rejected":true},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":0.0004875056887982008,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.0006148652601648044,"measured_direction_error":0.0007651683697996862,"rejected":false},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":0.0002167857712305106,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.0003220308684429313,"measured_direction_error":0.0008048728266531659,"rejected":false},{"target":[0.2,0.07,0.1],"rejected":true},{"target":[0.2,0.015,0.1],"reachable":true,"residual_m":0.00048306707991501585,"rejected":false},{"target":[0.2,0.015,0.1],"measured_error_m":0.00036708130634965653,"measured_direction_error":0.0007847257833440044,"rejected":false},{"target":[0.2,0.015,0.1],"rejected":true},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":0.00047482463491735577,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.0006005282530964912,"measured_direction_error":0.0007177493976851188,"rejected":false}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"ref-9","epoch":"so101-fixture","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-9","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.20000000000000015,"status":"completed","time_s":0.20200000000000015}},{"action":{"request_id":"ref-27","epoch":"so101-fixture","expected_revision":1492,"action_id":"close_gripper","parameters":{"position":0.0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"ref-27","runtime_revision":2853,"status":"completed","time_s":5.6979999999995945},"completion":{"action_id":"close_gripper","contact_object":"task_cube","dwell_s":0.19999999999997797,"status":"completed","time_s":5.6979999999995945}},{"action":{"request_id":"ref-63","epoch":"so101-fixture","expected_revision":5305,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-63","runtime_revision":6666,"status":"completed","time_s":13.316000000001116},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":13.316000000001116}}]
```

Guard faults: `[]`. Failure: none.

Independent final checks: `{'lifted': True, 'positioned': True, 'resting_height': True, 'released': True, 'linear_speed': True, 'angular_speed': True, 'settling_dwell': True}`.

Final object speed: linear `2.434588440218935e-16` m/s; angular `7.772390676531855e-16` rad/s.

Full raw commands, receipts and measured samples: [traces/final--generic-native.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/final--generic-native.json.gz).

### final/so101-wasm.json

Initial object: `[0.22, 0.015, -0.025]` m; final: `[0.19737689921499263, 0.014938798431985381, 0.10338652259272353]` m. Last validated state (not asserted current after a fault): `[0.19737689921499263, 0.014938798431985381, 0.10338652259272353]` m.

Target: `[0.2, 0.0005, 0.1]` m; horizontal error: `0.004283595802516061` m. Maximum observed lift: `0.05470966159015031` m; retention dwell: `None` s; settling dwell: `0.5000000000000001` s.

Side-force ranges: `[[0, 40.4032928893428], [0, 40.18235170443263]]` N (includes released zero). Recorded observations: 46; simulation time: 15.030000000001689 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":0.00015917621822639732,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.0002553166311129953},{"target":[0.22,0.015,-0.025],"reachable":true,"residual_m":9.874970525787829e-07,"rejected":false},{"target":[0.22,0.015,-0.025],"measured_error_m":0.0001481924197475294},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":0.0004886333555162877,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.00061597938886591},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":0.00021678522517997907,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.00032202827408805854},{"target":[0.2,0.015,0.1],"reachable":true,"residual_m":0.00048306699895724254,"rejected":false},{"target":[0.2,0.015,0.1],"measured_error_m":0.00039168770331716085},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":0.00047482359181690443,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.0006005272344678924}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"wasm-0","epoch":"so101-fixture","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"wasm-0","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":null},{"action":{"request_id":"wasm-3","epoch":"so101-fixture","expected_revision":1492,"action_id":"close_gripper","parameters":{"position":0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"wasm-3","runtime_revision":2853,"status":"completed","time_s":5.6979999999995945},"completion":null},{"action":{"request_id":"wasm-7","epoch":"so101-fixture","expected_revision":5305,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"wasm-7","runtime_revision":6666,"status":"completed","time_s":13.316000000001116},"completion":null}]
```

Guard faults: `[]`. Failure: none.

Independent final checks: `{'lifted': True, 'positioned': True, 'resting_height': True, 'released': True, 'linear_speed': True, 'angular_speed': True, 'settling_dwell': True}`.

Final object speed: linear `2.7649888644903474e-11` m/s; angular `3.1456202394070204e-10` rad/s.

Full raw commands, receipts and measured samples: [traces/final--so101-wasm.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/final--so101-wasm.json.gz).

### final/variant-a-native.json

Initial object: `[0.21, 0.015, -0.015]` m; final: `[0.21776433654596222, 0.014938798431985367, 0.0836625967338447]` m. Last validated state (not asserted current after a fault): `[0.21776433654596222, 0.014938798431985367, 0.0836625967338447]` m.

Target: `[0.22, 0.0005, 0.08]` m; horizontal error: `0.004291014555380811` m. Maximum observed lift: `0.05520717226071567` m; retention dwell: `0.5` s; settling dwell: `0.5000000000000001` s.

Side-force ranges: `[[0.0, 39.226479741529104], [0.0, 42.00571660079089]]` N (includes released zero). Recorded observations: 751; simulation time: 14.304000000001446 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[10.0,10.0,10.0],"rejected":true},{"target":[0.21,0.07,-0.015],"reachable":true,"residual_m":2.7318043327780134e-05,"rejected":false},{"target":[0.21,0.07,-0.015],"measured_error_m":0.0001450341419386097,"measured_direction_error":0.00067924189250153,"rejected":false},{"target":[0.21,0.07,-0.015],"rejected":true},{"target":[0.21,0.015,-0.015],"reachable":true,"residual_m":1.1713511804545357e-06,"rejected":false},{"target":[0.21,0.015,-0.015],"measured_error_m":0.00013829444242588503,"measured_direction_error":0.0006710917328379945,"rejected":false},{"target":[0.21,0.015,-0.015],"rejected":true},{"target":[0.21,0.07,-0.015],"reachable":true,"residual_m":1.201345482331237e-06,"rejected":false},{"target":[0.21,0.07,-0.015],"measured_error_m":0.00013330060127326998,"measured_direction_error":0.0007595208672954094,"rejected":false},{"target":[0.22,0.07,0.08],"reachable":true,"residual_m":3.249373885904499e-05,"rejected":false},{"target":[0.22,0.07,0.08],"measured_error_m":0.00017689588288517772,"measured_direction_error":0.0008507904239890423,"rejected":false},{"target":[0.22,0.07,0.08],"rejected":true},{"target":[0.22,0.015,0.08],"reachable":true,"residual_m":0.0004720731028272542,"rejected":false},{"target":[0.22,0.015,0.08],"measured_error_m":0.00033237808465988,"measured_direction_error":0.0008748291319368234,"rejected":false},{"target":[0.22,0.015,0.08],"rejected":true},{"target":[0.22,0.07,0.08],"reachable":true,"residual_m":0.0004443407827132187,"rejected":false},{"target":[0.22,0.07,0.08],"measured_error_m":0.0005821855061684872,"measured_direction_error":0.000745586812058836,"rejected":false}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"ref-9","epoch":"so101-fixture","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-9","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.20000000000000015,"status":"completed","time_s":0.20200000000000015}},{"action":{"request_id":"ref-27","epoch":"so101-fixture","expected_revision":1377,"action_id":"close_gripper","parameters":{"position":0.0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"ref-27","runtime_revision":2738,"status":"completed","time_s":5.46799999999962},"completion":{"action_id":"close_gripper","contact_object":"task_cube","dwell_s":0.19999999999997797,"status":"completed","time_s":5.46799999999962}},{"action":{"request_id":"ref-63","epoch":"so101-fixture","expected_revision":4949,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-63","runtime_revision":6310,"status":"completed","time_s":12.604000000000879},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":12.604000000000879}}]
```

Guard faults: `[]`. Failure: none.

Independent final checks: `{'lifted': True, 'positioned': True, 'resting_height': True, 'released': True, 'linear_speed': True, 'angular_speed': True, 'settling_dwell': True}`.

Final object speed: linear `2.4396991066154957e-16` m/s; angular `1.1772578862205987e-15` rad/s.

Full raw commands, receipts and measured samples: [traces/final--variant-a-native.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/final--variant-a-native.json.gz).

### final/variant-b-native.json

Initial object: `[0.23, 0.015, -0.035]` m; final: `[0.18768576918427948, 0.014938798431985402, 0.09361852585819148]` m. Last validated state (not asserted current after a fault): `[0.18768576918427948, 0.014938798431985402, 0.09361852585819148]` m.

Target: `[0.19, 0.0005, 0.09]` m; horizontal error: `0.004295275736763695` m. Maximum observed lift: `0.05536057227094204` m; retention dwell: `0.5` s; settling dwell: `0.5000000000000001` s.

Side-force ranges: `[[0.0, 41.36416411167447], [0.0, 42.70052337771683]]` N (includes released zero). Recorded observations: 809; simulation time: 15.430000000001822 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[10.0,10.0,10.0],"rejected":true},{"target":[0.23,0.07,-0.035],"reachable":true,"residual_m":1.903489641775665e-06,"rejected":false},{"target":[0.23,0.07,-0.035],"measured_error_m":0.00014185848773968536,"measured_direction_error":0.0007712203547213318,"rejected":false},{"target":[0.23,0.07,-0.035],"rejected":true},{"target":[0.23,0.015,-0.035],"reachable":true,"residual_m":0.0004764594629350034,"rejected":false},{"target":[0.23,0.015,-0.035],"measured_error_m":0.0006206577266011342,"measured_direction_error":0.0007137046836081549,"rejected":false},{"target":[0.23,0.015,-0.035],"rejected":true},{"target":[0.23,0.07,-0.035],"reachable":true,"residual_m":0.0004556401323277188,"rejected":false},{"target":[0.23,0.07,-0.035],"measured_error_m":0.0006007048705454607,"measured_direction_error":0.0008060853584541232,"rejected":false},{"target":[0.19,0.07,0.09],"reachable":true,"residual_m":0.00039114871308619395,"rejected":false},{"target":[0.19,0.07,0.09],"measured_error_m":0.0004862790130610896,"measured_direction_error":0.0007484888085230516,"rejected":false},{"target":[0.19,0.07,0.09],"rejected":true},{"target":[0.19,0.015,0.09],"reachable":true,"residual_m":1.0762422421579484e-06,"rejected":false},{"target":[0.19,0.015,0.09],"measured_error_m":0.0001382702530370387,"measured_direction_error":0.0006714449637220467,"rejected":false},{"target":[0.19,0.015,0.09],"rejected":true},{"target":[0.19,0.07,0.09],"reachable":true,"residual_m":1.107237693548481e-06,"rejected":false},{"target":[0.19,0.07,0.09],"measured_error_m":0.0001249232408898892,"measured_direction_error":0.0007075077987436589,"rejected":false}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"ref-9","epoch":"so101-fixture","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-9","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.20000000000000015,"status":"completed","time_s":0.20200000000000015}},{"action":{"request_id":"ref-27","epoch":"so101-fixture","expected_revision":1632,"action_id":"close_gripper","parameters":{"position":0.0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"ref-27","runtime_revision":2993,"status":"completed","time_s":5.977999999999564},"completion":{"action_id":"close_gripper","contact_object":"task_cube","dwell_s":0.19999999999997797,"status":"completed","time_s":5.977999999999564}},{"action":{"request_id":"ref-63","epoch":"so101-fixture","expected_revision":5491,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-63","runtime_revision":6852,"status":"completed","time_s":13.68800000000124},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":13.68800000000124}}]
```

Guard faults: `[]`. Failure: none.

Independent final checks: `{'lifted': True, 'positioned': True, 'resting_height': True, 'released': True, 'linear_speed': True, 'angular_speed': True, 'settling_dwell': True}`.

Final object speed: linear `2.5023071174555877e-16` m/s; angular `1.0110060202771197e-15` rad/s.

Full raw commands, receipts and measured samples: [traces/final--variant-b-native.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/final--variant-b-native.json.gz).

### generic/trial.json

Initial object: `[0.22, 0.015, -0.025]` m; final: `[0.1974448239339052, 0.014938798431985385, 0.10344820957249577]` m. Last validated state (not asserted current after a fault): `[0.1974448239339052, 0.014938798431985385, 0.10344820957249577]` m.

Target: `[0.2, 0.0005, 0.1]` m; horizontal error: `0.004291744864806763` m. Maximum observed lift: `0.05453259251601378` m; retention dwell: `0.5` s; settling dwell: `0.5000000000000001` s.

Side-force ranges: `[[0.0, 39.29225345582909], [0.0, 39.34469876587834]]` N (includes released zero). Recorded observations: 62; simulation time: 15.030000000001689 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[10.0,10.0,10.0],"rejected":true},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":0.00015917621818307292,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.0002553166310786211,"measured_direction_error":0.0007104145528434117,"rejected":false},{"target":[0.22,0.015,-0.025],"reachable":true,"residual_m":9.874970523229273e-07,"rejected":false},{"target":[0.22,0.015,-0.025],"measured_error_m":0.0001481924197514621,"measured_direction_error":0.0007128627883687445,"rejected":false},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":0.0004875056887982008,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.0006148652601648044,"measured_direction_error":0.0007651683697996862,"rejected":false},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":0.00021678577122533795,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.000322030868442378,"measured_direction_error":0.0008048728267729088,"rejected":false},{"target":[0.2,0.015,0.1],"reachable":true,"residual_m":0.00048306708003375236,"rejected":false},{"target":[0.2,0.015,0.1],"measured_error_m":0.00036708130645193225,"measured_direction_error":0.0007847257830016075,"rejected":false},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":0.00047482463492360994,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.0006005282530938008,"measured_direction_error":0.0007177493973525978,"rejected":false}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"ref-3","epoch":"so101-fixture","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-3","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.20000000000000015,"status":"completed","time_s":0.20200000000000015}},{"action":{"request_id":"ref-13","epoch":"so101-fixture","expected_revision":1492,"action_id":"close_gripper","parameters":{"position":0.0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"ref-13","runtime_revision":2853,"status":"completed","time_s":5.6979999999995945},"completion":{"action_id":"close_gripper","contact_object":"task_cube","dwell_s":0.19999999999997797,"status":"completed","time_s":5.6979999999995945}},{"action":{"request_id":"ref-37","epoch":"so101-fixture","expected_revision":5305,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-37","runtime_revision":6666,"status":"completed","time_s":13.316000000001116},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":13.316000000001116}}]
```

Guard faults: `[]`. Failure: none.

Independent final checks: `{'lifted': True, 'positioned': True, 'resting_height': True, 'released': True, 'linear_speed': True, 'angular_speed': True, 'settling_dwell': True}`.

Final object speed: linear `2.4740452001062045e-16` m/s; angular `2.3343005432750167e-16` rad/s.

Full raw commands, receipts and measured samples: [traces/generic--trial.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/generic--trial.json.gz).

### initial/trial.json

Initial object: `None` m; final: `None` m. Last validated state (not asserted current after a fault): `None` m.

Target: `None` m; horizontal error: `None` m. Maximum observed lift: `None` m; retention dwell: `None` s; settling dwell: `None` s.

Side-force ranges: `None` N (includes released zero). Recorded observations: 0; simulation time: None s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[]
```

Gripper commands/completion:
```json
[]
```

Guard faults: `[]`. Failure: Expecting value: line 1 column 1 (char 0).

Independent final checks: `{'lifted': False, 'positioned': False, 'resting_height': False, 'released': False, 'linear_speed': False, 'angular_speed': False, 'settling_dwell': False}`.

Final object speed: linear `None` m/s; angular `None` rad/s.

Full raw commands, receipts and measured samples: [traces/initial--trial.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/initial--trial.json.gz).

### parity/gantry-native.json

Initial object: `[0.22, 0.015, -0.025]` m; final: `None` m. Last validated state (not asserted current after a fault): `[0.2200000000000003, 0.06766155780743503, -0.025000000000001518]` m.

Target: `[0.2, 0.0005, 0.1]` m; horizontal error: `0.1265898890117232` m. Maximum observed lift: `0.053376336560240795` m; retention dwell: `None` s; settling dwell: `None` s.

Side-force ranges: `[[0.0, 20.000000000000014], [0.0, 20.000000000000014]]` N (includes released zero). Recorded observations: 385; simulation time: 7.619999999999383 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[10.0,10.0,10.0],"rejected":true},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":1.143935658066018e-08,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.000392394451805716,"measured_direction_error":2.220446049250313e-16,"rejected":false},{"target":[0.22,0.015,-0.025],"reachable":true,"residual_m":1.860758694002851e-08,"rejected":false},{"target":[0.22,0.015,-0.025],"measured_error_m":0.0003923799637190282,"measured_direction_error":2.220446049250313e-16,"rejected":false},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":1.9392361993997298e-08,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.0004005946145956424,"measured_direction_error":2.220446049250313e-16,"rejected":false},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":5.063615852725044e-09,"rejected":false},{"target":[0.2,0.07,0.1],"rejected":false}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"ref-3","epoch":"gantry","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-3","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.20000000000000015,"status":"completed","time_s":0.20200000000000015}},{"action":{"request_id":"ref-13","epoch":"gantry","expected_revision":2244,"action_id":"close_gripper","parameters":{"position":0.0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"ref-13","runtime_revision":2762,"status":"completed","time_s":5.5159999999996145},"completion":{"action_id":"close_gripper","contact_object":"payload","dwell_s":0.19999999999997797,"status":"completed","time_s":5.5159999999996145}}]
```

Guard faults: `['EXECUTION at runtime: Physical penetration limit exceeded']`. Failure: {'cartesian_direction_error': None, 'cartesian_error_m': None, 'cartesian_verified': False, 'completion': None, 'feedback_valid': False, 'observation': None, 'receipt': {'action_id': 'arm_joints', 'error': 'EXECUTION at runtime: Physical penetration limit exceeded', 'feedback_valid': False, 'request_id': 'ref-31', 'runtime_revision': 3818, 'status': 'faulted', 'time_s': 7.621999999999383}, 'recorded_observations': [], 'status': 'faulted'}.

Independent final checks: `{'lifted': True, 'positioned': False, 'resting_height': False, 'released': False, 'linear_speed': False, 'angular_speed': False, 'settling_dwell': False}`.

Final object speed: linear `None` m/s; angular `None` rad/s.

Full raw commands, receipts and measured samples: [traces/parity--gantry-native.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/parity--gantry-native.json.gz).

### parity/gantry-wasm.json

Initial object: `[0.22, 0.015, -0.025]` m; final: `[0.20000000000006307, 0.014960113852889017, 0.10000018099359531]` m. Last validated state (not asserted current after a fault): `[0.20000000000006307, 0.014960113852889017, 0.10000018099359531]` m.

Target: `[0.2, 0.0005, 0.1]` m; horizontal error: `1.8099359530566727e-07` m. Maximum observed lift: `0.05320658181382207` m; retention dwell: `None` s; settling dwell: `0.5000000000000001` s.

Side-force ranges: `[[0, 20.000000002925802], [0, 20.00000003206144]]` N (includes released zero). Recorded observations: 46; simulation time: 15.660000000001899 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":1.143935658066018e-08,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.000392394451805716},{"target":[0.22,0.015,-0.025],"reachable":true,"residual_m":1.860758694002851e-08,"rejected":false},{"target":[0.22,0.015,-0.025],"measured_error_m":0.0003923799637190282},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":1.9392361993997298e-08,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.0004005946145956424},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":5.063615852725044e-09,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.0004005750162576789},{"target":[0.2,0.015,0.1],"reachable":true,"residual_m":1.859940638310195e-08,"rejected":false},{"target":[0.2,0.015,0.1],"measured_error_m":0.0003861916732215403},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":1.9392362007875086e-08,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.0003924196598907165}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"wasm-0","epoch":"gantry","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"wasm-0","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":null},{"action":{"request_id":"wasm-3","epoch":"gantry","expected_revision":2244,"action_id":"close_gripper","parameters":{"position":0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"wasm-3","runtime_revision":2762,"status":"completed","time_s":5.5159999999996145},"completion":null},{"action":{"request_id":"wasm-7","epoch":"gantry","expected_revision":6269,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"wasm-7","runtime_revision":6787,"status":"completed","time_s":13.558000000001197},"completion":null}]
```

Guard faults: `[]`. Failure: none.

Independent final checks: `{'lifted': True, 'positioned': True, 'resting_height': True, 'released': True, 'linear_speed': True, 'angular_speed': True, 'settling_dwell': True}`.

Final object speed: linear `9.087240992806846e-11` m/s; angular `4.041428210098452e-09` rad/s.

Full raw commands, receipts and measured samples: [traces/parity--gantry-wasm.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/parity--gantry-wasm.json.gz).

### parity/so101-wasm.json

Initial object: `[0.22, 0.015, -0.025]` m; final: `[0.19737689921499263, 0.014938798431985381, 0.10338652259272353]` m. Last validated state (not asserted current after a fault): `[0.19737689921499263, 0.014938798431985381, 0.10338652259272353]` m.

Target: `[0.2, 0.0005, 0.1]` m; horizontal error: `0.004283595802516061` m. Maximum observed lift: `0.05470966159015031` m; retention dwell: `None` s; settling dwell: `0.5000000000000001` s.

Side-force ranges: `[[0, 40.4032928893428], [0, 40.18235170443263]]` N (includes released zero). Recorded observations: 46; simulation time: 15.030000000001689 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":0.00015917621822639732,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.0002553166311129953},{"target":[0.22,0.015,-0.025],"reachable":true,"residual_m":9.874970525787829e-07,"rejected":false},{"target":[0.22,0.015,-0.025],"measured_error_m":0.0001481924197475294},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":0.0004886333555162877,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.00061597938886591},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":0.00021678522517997907,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.00032202827408805854},{"target":[0.2,0.015,0.1],"reachable":true,"residual_m":0.00048306699895724254,"rejected":false},{"target":[0.2,0.015,0.1],"measured_error_m":0.00039168770331716085},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":0.00047482359181690443,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.0006005272344678924}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"wasm-0","epoch":"so101-fixture","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"wasm-0","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":null},{"action":{"request_id":"wasm-3","epoch":"so101-fixture","expected_revision":1492,"action_id":"close_gripper","parameters":{"position":0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"wasm-3","runtime_revision":2853,"status":"completed","time_s":5.6979999999995945},"completion":null},{"action":{"request_id":"wasm-7","epoch":"so101-fixture","expected_revision":5305,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"wasm-7","runtime_revision":6666,"status":"completed","time_s":13.316000000001116},"completion":null}]
```

Guard faults: `[]`. Failure: none.

Independent final checks: `{'lifted': True, 'positioned': True, 'resting_height': True, 'released': True, 'linear_speed': True, 'angular_speed': True, 'settling_dwell': True}`.

Final object speed: linear `2.7649888644903474e-11` m/s; angular `3.1456202394070204e-10` rad/s.

Full raw commands, receipts and measured samples: [traces/parity--so101-wasm.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/parity--so101-wasm.json.gz).

### parity-attempt-1/gantry-native.json

Initial object: `[0.22, 0.015, -0.025]` m; final: `None` m. Last validated state (not asserted current after a fault): `[0.22000000000000025, 0.0683984305151762, -0.02500000000000148]` m.

Target: `[0.2, 0.0005, 0.1]` m; horizontal error: `0.12658988901172313` m. Maximum observed lift: `0.05394345449557235` m; retention dwell: `None` s; settling dwell: `None` s.

Side-force ranges: `[[0.0, 20.00000000000001], [0.0, 20.000000000000007]]` N (includes released zero). Recorded observations: 26; simulation time: 5.019999999999669 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[10.0,10.0,10.0],"rejected":true},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":1.143935658066018e-08,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.0003923943375467701,"measured_direction_error":2.220446049250313e-16,"rejected":false},{"target":[0.22,0.015,-0.025],"reachable":true,"residual_m":1.860758705452026e-08,"rejected":false},{"target":[0.22,0.015,-0.025],"measured_error_m":0.00039237938872736626,"measured_direction_error":2.220446049250313e-16,"rejected":false},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":1.9392361993997298e-08,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.00040059460350101717,"measured_direction_error":2.220446049250313e-16,"rejected":false},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":5.063615852725044e-09,"rejected":false},{"target":[0.2,0.07,0.1],"rejected":false}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"ref-3","epoch":"gantry","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-3","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.20000000000000015,"status":"completed","time_s":0.20200000000000015}},{"action":{"request_id":"ref-13","epoch":"gantry","expected_revision":1282,"action_id":"close_gripper","parameters":{"position":0.0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"ref-13","runtime_revision":1800,"status":"completed","time_s":3.591999999999826},"completion":{"action_id":"close_gripper","contact_object":"payload","dwell_s":0.19999999999997797,"status":"completed","time_s":3.591999999999826}}]
```

Guard faults: `['EXECUTION at runtime: Physical penetration limit exceeded']`. Failure: {'cartesian_direction_error': None, 'cartesian_error_m': None, 'cartesian_verified': False, 'completion': None, 'feedback_valid': False, 'observation': None, 'receipt': {'action_id': 'arm_joints', 'error': 'EXECUTION at runtime: Physical penetration limit exceeded', 'feedback_valid': False, 'request_id': 'ref-31', 'runtime_revision': 2518, 'status': 'faulted', 'time_s': 5.021999999999669}, 'status': 'faulted'}.

Independent final checks: `{'lifted': True, 'positioned': False, 'resting_height': False, 'released': False, 'linear_speed': False, 'angular_speed': False, 'settling_dwell': False}`.

Final object speed: linear `None` m/s; angular `None` rad/s.

Full raw commands, receipts and measured samples: [traces/parity-attempt-1--gantry-native.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/parity-attempt-1--gantry-native.json.gz).

### parity-attempt-1/gantry-wasm.json

Initial object: `[0.22, 0.015, -0.025]` m; final: `[0.20000000000017382, 0.014960113852889036, 0.10000016354000374]` m. Last validated state (not asserted current after a fault): `[0.20000000000017382, 0.014960113852889036, 0.10000016354000374]` m.

Target: `[0.2, 0.0005, 0.1]` m; horizontal error: `1.6354000373373443e-07` m. Maximum observed lift: `0.05394345455878806` m; retention dwell: `None` s; settling dwell: `0.5000000000000001` s.

Side-force ranges: `[[0, 20.00000000013339], [0, 20.000000033770974]]` N (includes released zero). Recorded observations: 46; simulation time: 10.158000000000062 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":1.143935658066018e-08,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.00039239433754677006},{"target":[0.22,0.015,-0.025],"reachable":true,"residual_m":1.860758705452026e-08,"rejected":false},{"target":[0.22,0.015,-0.025],"measured_error_m":0.00039237938872736626},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":1.9392361993997298e-08,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.00040059460350101717},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":5.063615852725044e-09,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.00040057501544753655},{"target":[0.2,0.015,0.1],"reachable":true,"residual_m":1.859940638310195e-08,"rejected":false},{"target":[0.2,0.015,0.1],"measured_error_m":0.0003860014545422054},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":1.9392362007875086e-08,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.00039241964726381695}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"wasm-0","epoch":"gantry","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"wasm-0","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":null},{"action":{"request_id":"wasm-3","epoch":"gantry","expected_revision":1282,"action_id":"close_gripper","parameters":{"position":0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"wasm-3","runtime_revision":1800,"status":"completed","time_s":3.591999999999826},"completion":null},{"action":{"request_id":"wasm-7","epoch":"gantry","expected_revision":3856,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"wasm-7","runtime_revision":4374,"status":"completed","time_s":8.731999999999585},"completion":null}]
```

Guard faults: `[]`. Failure: none.

Independent final checks: `{'lifted': True, 'positioned': True, 'resting_height': True, 'released': True, 'linear_speed': True, 'angular_speed': True, 'settling_dwell': True}`.

Final object speed: linear `1.0304024794897259e-10` m/s; angular `2.847391141132401e-09` rad/s.

Full raw commands, receipts and measured samples: [traces/parity-attempt-1--gantry-wasm.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/parity-attempt-1--gantry-wasm.json.gz).

### parity-attempt-1/so101-wasm.json

Initial object: `None` m; final: `None` m. Last validated state (not asserted current after a fault): `None` m.

Target: `None` m; horizontal error: `None` m. Maximum observed lift: `None` m; retention dwell: `None` s; settling dwell: `None` s.

Side-force ranges: `None` N (includes released zero). Recorded observations: 0; simulation time: None s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[]
```

Gripper commands/completion:
```json
[]
```

Guard faults: `[]`. Failure: Error: OBSERVATION at embodied: Invalid identity, configuration pin or feedback.

Independent final checks: `{'lifted': False, 'positioned': False, 'resting_height': False, 'released': False, 'linear_speed': False, 'angular_speed': False, 'settling_dwell': False}`.

Final object speed: linear `None` m/s; angular `None` rad/s.

Full raw commands, receipts and measured samples: [traces/parity-attempt-1--so101-wasm.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/parity-attempt-1--so101-wasm.json.gz).

### trials/gantry.json

Initial object: `[0.22, 0.015, -0.025]` m; final: `None` m. Last validated state (not asserted current after a fault): `[0.219999999999999, 0.014960113484808597, -0.02500000000000061]` m.

Target: `[0.2, 0.0005, 0.1]` m; horizontal error: `0.12658988901172208` m. Maximum observed lift: `0.0` m; retention dwell: `None` s; settling dwell: `None` s.

Side-force ranges: `[[0.0, 0.0], [0.0, 0.0]]` N (includes released zero). Recorded observations: 4; simulation time: 0.20200000000000015 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[10.0,10.0,10.0],"rejected":true},{"target":[0.22,0.07,-0.025],"rejected":true}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"ref-3","epoch":"gantry","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-3","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.20000000000000015,"status":"completed","time_s":0.20200000000000015}}]
```

Guard faults: `[]`. Failure: {'error': 'IK at manipulation: No IK solution found within bounded local search', 'ok': False}.

Independent final checks: `{'lifted': False, 'positioned': False, 'resting_height': False, 'released': False, 'linear_speed': False, 'angular_speed': False, 'settling_dwell': False}`.

Final object speed: linear `None` m/s; angular `None` rad/s.

Full raw commands, receipts and measured samples: [traces/trials--gantry.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/trials--gantry.json.gz).

### trials/variant-a.json

Initial object: `[0.21, 0.015, -0.015]` m; final: `[0.21776433654586957, 0.014938798431985374, 0.08366259673379066]` m. Last validated state (not asserted current after a fault): `[0.21776433654586957, 0.014938798431985374, 0.08366259673379066]` m.

Target: `[0.22, 0.0005, 0.08]` m; horizontal error: `0.004291014555382955` m. Maximum observed lift: `0.05451216098474171` m; retention dwell: `0.5` s; settling dwell: `0.5000000000000001` s.

Side-force ranges: `[[0.0, 39.15847296537997], [0.0, 39.3451371306664]]` N (includes released zero). Recorded observations: 62; simulation time: 14.304000000001446 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[10.0,10.0,10.0],"rejected":true},{"target":[0.21,0.07,-0.015],"reachable":true,"residual_m":2.7318043327780134e-05,"rejected":false},{"target":[0.21,0.07,-0.015],"measured_error_m":0.0001450341419386097,"measured_direction_error":0.00067924189250153,"rejected":false},{"target":[0.21,0.015,-0.015],"reachable":true,"residual_m":1.1713511804545357e-06,"rejected":false},{"target":[0.21,0.015,-0.015],"measured_error_m":0.00013829444242588503,"measured_direction_error":0.0006710917328379945,"rejected":false},{"target":[0.21,0.07,-0.015],"reachable":true,"residual_m":1.201345482331237e-06,"rejected":false},{"target":[0.21,0.07,-0.015],"measured_error_m":0.00013330060127326998,"measured_direction_error":0.0007595208672954094,"rejected":false},{"target":[0.22,0.07,0.08],"reachable":true,"residual_m":3.249373885777495e-05,"rejected":false},{"target":[0.22,0.07,0.08],"measured_error_m":0.00017689588289023213,"measured_direction_error":0.0008507904239865147,"rejected":false},{"target":[0.22,0.015,0.08],"reachable":true,"residual_m":0.0004720731027299902,"rejected":false},{"target":[0.22,0.015,0.08],"measured_error_m":0.00033237808456217175,"measured_direction_error":0.0008748291318396456,"rejected":false},{"target":[0.22,0.07,0.08],"reachable":true,"residual_m":0.00044434078282603034,"rejected":false},{"target":[0.22,0.07,0.08],"measured_error_m":0.0005821855062825009,"measured_direction_error":0.0007455868122126175,"rejected":false}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"ref-3","epoch":"so101-fixture","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-3","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.20000000000000015,"status":"completed","time_s":0.20200000000000015}},{"action":{"request_id":"ref-13","epoch":"so101-fixture","expected_revision":1377,"action_id":"close_gripper","parameters":{"position":0.0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"ref-13","runtime_revision":2738,"status":"completed","time_s":5.46799999999962},"completion":{"action_id":"close_gripper","contact_object":"task_cube","dwell_s":0.19999999999997797,"status":"completed","time_s":5.46799999999962}},{"action":{"request_id":"ref-37","epoch":"so101-fixture","expected_revision":4949,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-37","runtime_revision":6310,"status":"completed","time_s":12.604000000000879},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":12.604000000000879}}]
```

Guard faults: `[]`. Failure: none.

Independent final checks: `{'lifted': True, 'positioned': True, 'resting_height': True, 'released': True, 'linear_speed': True, 'angular_speed': True, 'settling_dwell': True}`.

Final object speed: linear `2.402186642575258e-16` m/s; angular `1.0228720345981957e-15` rad/s.

Full raw commands, receipts and measured samples: [traces/trials--variant-a.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/trials--variant-a.json.gz).

### trials/variant-b.json

Initial object: `[0.23, 0.015, -0.035]` m; final: `[0.18768576918427948, 0.014938798431985402, 0.09361852585819148]` m. Last validated state (not asserted current after a fault): `[0.18768576918427948, 0.014938798431985402, 0.09361852585819148]` m.

Target: `[0.19, 0.0005, 0.09]` m; horizontal error: `0.004295275736763695` m. Maximum observed lift: `0.0551551553939653` m; retention dwell: `0.5` s; settling dwell: `0.5000000000000001` s.

Side-force ranges: `[[0.0, 39.607619716706054], [0.0, 39.60162977956585]]` N (includes released zero). Recorded observations: 62; simulation time: 15.430000000001822 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[10.0,10.0,10.0],"rejected":true},{"target":[0.23,0.07,-0.035],"reachable":true,"residual_m":1.903489641775665e-06,"rejected":false},{"target":[0.23,0.07,-0.035],"measured_error_m":0.00014185848773968536,"measured_direction_error":0.0007712203547213318,"rejected":false},{"target":[0.23,0.015,-0.035],"reachable":true,"residual_m":0.0004764594629350034,"rejected":false},{"target":[0.23,0.015,-0.035],"measured_error_m":0.0006206577266011342,"measured_direction_error":0.0007137046836081549,"rejected":false},{"target":[0.23,0.07,-0.035],"reachable":true,"residual_m":0.0004556401323277188,"rejected":false},{"target":[0.23,0.07,-0.035],"measured_error_m":0.0006007048705454607,"measured_direction_error":0.0008060853584541232,"rejected":false},{"target":[0.19,0.07,0.09],"reachable":true,"residual_m":0.00039114871308619395,"rejected":false},{"target":[0.19,0.07,0.09],"measured_error_m":0.0004862790130610896,"measured_direction_error":0.0007484888085230516,"rejected":false},{"target":[0.19,0.015,0.09],"reachable":true,"residual_m":1.0762422421579484e-06,"rejected":false},{"target":[0.19,0.015,0.09],"measured_error_m":0.0001382702530370387,"measured_direction_error":0.0006714449637220467,"rejected":false},{"target":[0.19,0.07,0.09],"reachable":true,"residual_m":1.107237693548481e-06,"rejected":false},{"target":[0.19,0.07,0.09],"measured_error_m":0.0001249232408898892,"measured_direction_error":0.0007075077987436589,"rejected":false}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"ref-3","epoch":"so101-fixture","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-3","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.20000000000000015,"status":"completed","time_s":0.20200000000000015}},{"action":{"request_id":"ref-13","epoch":"so101-fixture","expected_revision":1632,"action_id":"close_gripper","parameters":{"position":0.0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"ref-13","runtime_revision":2993,"status":"completed","time_s":5.977999999999564},"completion":{"action_id":"close_gripper","contact_object":"task_cube","dwell_s":0.19999999999997797,"status":"completed","time_s":5.977999999999564}},{"action":{"request_id":"ref-37","epoch":"so101-fixture","expected_revision":5491,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-37","runtime_revision":6852,"status":"completed","time_s":13.68800000000124},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":13.68800000000124}}]
```

Guard faults: `[]`. Failure: none.

Independent final checks: `{'lifted': True, 'positioned': True, 'resting_height': True, 'released': True, 'linear_speed': True, 'angular_speed': True, 'settling_dwell': True}`.

Final object speed: linear `2.5023071174555877e-16` m/s; angular `1.0110060202771197e-15` rad/s.

Full raw commands, receipts and measured samples: [traces/trials--variant-b.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/trials--variant-b.json.gz).

### validated-before-schema-check/gantry-final-native.json

Initial object: `[0.22, 0.015, -0.025]` m; final: `[0.19999021991649737, 0.014960113852889036, 0.10000169461545888]` m. Last validated state (not asserted current after a fault): `[0.19999021991649737, 0.014960113852889036, 0.10000169461545888]` m.

Target: `[0.2, 0.0005, 0.1]` m; horizontal error: `9.925812554748127e-06` m. Maximum observed lift: `0.05276084197218382` m; retention dwell: `0.5` s; settling dwell: `0.5000000000000001` s.

Side-force ranges: `[[0.0, 5.231157841012776], [0.0, 5.249824497044266]]` N (includes released zero). Recorded observations: 821; simulation time: 15.660000000001899 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[10.0,10.0,10.0],"rejected":true},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":1.143935658066018e-08,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.000392394451805716,"measured_direction_error":2.220446049250313e-16,"rejected":false},{"target":[0.22,0.07,-0.025],"rejected":true},{"target":[0.22,0.015,-0.025],"reachable":true,"residual_m":1.860758694002851e-08,"rejected":false},{"target":[0.22,0.015,-0.025],"measured_error_m":0.0003923799637190282,"measured_direction_error":2.220446049250313e-16,"rejected":false},{"target":[0.22,0.015,-0.025],"rejected":true},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":1.9392361993997298e-08,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.00040059461455169143,"measured_direction_error":2.220446049250313e-16,"rejected":false},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":5.063615852725044e-09,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.00040057501601006086,"measured_direction_error":2.220446049250313e-16,"rejected":false},{"target":[0.2,0.07,0.1],"rejected":true},{"target":[0.2,0.015,0.1],"reachable":true,"residual_m":1.859940638310195e-08,"rejected":false},{"target":[0.2,0.015,0.1],"measured_error_m":0.0003904797330175954,"measured_direction_error":2.220446049250313e-16,"rejected":false},{"target":[0.2,0.015,0.1],"rejected":true},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":1.9392362007875086e-08,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.0003924196598907165,"measured_direction_error":2.220446049250313e-16,"rejected":false}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"ref-9","epoch":"gantry","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-9","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.20000000000000015,"status":"completed","time_s":0.20200000000000015}},{"action":{"request_id":"ref-27","epoch":"gantry","expected_revision":2244,"action_id":"close_gripper","parameters":{"position":0.0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"ref-27","runtime_revision":2762,"status":"completed","time_s":5.5159999999996145},"completion":{"action_id":"close_gripper","contact_object":"payload","dwell_s":0.19999999999997797,"status":"completed","time_s":5.5159999999996145}},{"action":{"request_id":"ref-63","epoch":"gantry","expected_revision":6269,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-63","runtime_revision":6787,"status":"completed","time_s":13.558000000001197},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":13.558000000001197}}]
```

Guard faults: `[]`. Failure: none.

Independent final checks: `{'lifted': True, 'positioned': True, 'resting_height': True, 'released': True, 'linear_speed': True, 'angular_speed': True, 'settling_dwell': True}`.

Final object speed: linear `2.582680999068948e-16` m/s; angular `4.8734135942657e-16` rad/s.

Full raw commands, receipts and measured samples: [traces/validated-before-schema-check--gantry-final-native.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/validated-before-schema-check--gantry-final-native.json.gz).

### validated-before-schema-check/gantry-wasm.json

Initial object: `[0.22, 0.015, -0.025]` m; final: `[0.19999999980099684, 0.01496011385288903, 0.10000047041629614]` m. Last validated state (not asserted current after a fault): `[0.19999999980099684, 0.01496011385288903, 0.10000047041629614]` m.

Target: `[0.2, 0.0005, 0.1]` m; horizontal error: `4.704163382316474e-07` m. Maximum observed lift: `0.052513618077302676` m; retention dwell: `None` s; settling dwell: `0.5000000000000001` s.

Side-force ranges: `[[0, 5.000000020004925], [0, 5.0000000209500275]]` N (includes released zero). Recorded observations: 46; simulation time: 15.660000000001899 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":1.143935658066018e-08,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.000392394451805716},{"target":[0.22,0.015,-0.025],"reachable":true,"residual_m":1.860758694002851e-08,"rejected":false},{"target":[0.22,0.015,-0.025],"measured_error_m":0.0003923799637190282},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":1.9392361993997298e-08,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.00040059461455169143},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":5.063615852725044e-09,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.0004005750160695928},{"target":[0.2,0.015,0.1],"reachable":true,"residual_m":1.859940638310195e-08,"rejected":false},{"target":[0.2,0.015,0.1],"measured_error_m":0.0003902380905702451},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":1.9392362007875086e-08,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.0003924196598907165}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"wasm-0","epoch":"gantry","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"wasm-0","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":null},{"action":{"request_id":"wasm-3","epoch":"gantry","expected_revision":2244,"action_id":"close_gripper","parameters":{"position":0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"wasm-3","runtime_revision":2762,"status":"completed","time_s":5.5159999999996145},"completion":null},{"action":{"request_id":"wasm-7","epoch":"gantry","expected_revision":6269,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"wasm-7","runtime_revision":6787,"status":"completed","time_s":13.558000000001197},"completion":null}]
```

Guard faults: `[]`. Failure: none.

Independent final checks: `{'lifted': True, 'positioned': True, 'resting_height': True, 'released': True, 'linear_speed': True, 'angular_speed': True, 'settling_dwell': True}`.

Final object speed: linear `1.4319930746678422e-10` m/s; angular `1.292986328605434e-08` rad/s.

Full raw commands, receipts and measured samples: [traces/validated-before-schema-check--gantry-wasm.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/validated-before-schema-check--gantry-wasm.json.gz).

### validated-before-schema-check/generic-native.json

Initial object: `[0.22, 0.015, -0.025]` m; final: `[0.1974448239338465, 0.014938798431985369, 0.10344820957255835]` m. Last validated state (not asserted current after a fault): `[0.1974448239338465, 0.014938798431985369, 0.10344820957255835]` m.

Target: `[0.2, 0.0005, 0.1]` m; horizontal error: `0.004291744864891989` m. Maximum observed lift: `0.054539494999582855` m; retention dwell: `0.5` s; settling dwell: `0.5000000000000001` s.

Side-force ranges: `[[0.0, 39.296060929653606], [0.0, 42.035572047042]]` N (includes released zero). Recorded observations: 788; simulation time: 15.030000000001689 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[10.0,10.0,10.0],"rejected":true},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":0.00015917621818307292,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.0002553166310786211,"measured_direction_error":0.0007104145528434117,"rejected":false},{"target":[0.22,0.07,-0.025],"rejected":true},{"target":[0.22,0.015,-0.025],"reachable":true,"residual_m":9.874970523229273e-07,"rejected":false},{"target":[0.22,0.015,-0.025],"measured_error_m":0.0001481924197514621,"measured_direction_error":0.0007128627883687445,"rejected":false},{"target":[0.22,0.015,-0.025],"rejected":true},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":0.0004875056887982008,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.0006148652601648044,"measured_direction_error":0.0007651683697996862,"rejected":false},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":0.0002167857712305106,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.0003220308684429313,"measured_direction_error":0.0008048728266531659,"rejected":false},{"target":[0.2,0.07,0.1],"rejected":true},{"target":[0.2,0.015,0.1],"reachable":true,"residual_m":0.00048306707991501585,"rejected":false},{"target":[0.2,0.015,0.1],"measured_error_m":0.00036708130634965653,"measured_direction_error":0.0007847257833440044,"rejected":false},{"target":[0.2,0.015,0.1],"rejected":true},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":0.00047482463491735577,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.0006005282530964912,"measured_direction_error":0.0007177493976851188,"rejected":false}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"ref-9","epoch":"so101-fixture","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-9","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.20000000000000015,"status":"completed","time_s":0.20200000000000015}},{"action":{"request_id":"ref-27","epoch":"so101-fixture","expected_revision":1492,"action_id":"close_gripper","parameters":{"position":0.0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"ref-27","runtime_revision":2853,"status":"completed","time_s":5.6979999999995945},"completion":{"action_id":"close_gripper","contact_object":"task_cube","dwell_s":0.19999999999997797,"status":"completed","time_s":5.6979999999995945}},{"action":{"request_id":"ref-63","epoch":"so101-fixture","expected_revision":5305,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-63","runtime_revision":6666,"status":"completed","time_s":13.316000000001116},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":13.316000000001116}}]
```

Guard faults: `[]`. Failure: none.

Independent final checks: `{'lifted': True, 'positioned': True, 'resting_height': True, 'released': True, 'linear_speed': True, 'angular_speed': True, 'settling_dwell': True}`.

Final object speed: linear `2.434588440218935e-16` m/s; angular `7.772390676531855e-16` rad/s.

Full raw commands, receipts and measured samples: [traces/validated-before-schema-check--generic-native.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/validated-before-schema-check--generic-native.json.gz).

### validated-before-schema-check/so101-wasm.json

Initial object: `[0.22, 0.015, -0.025]` m; final: `[0.19737689921499263, 0.014938798431985381, 0.10338652259272353]` m. Last validated state (not asserted current after a fault): `[0.19737689921499263, 0.014938798431985381, 0.10338652259272353]` m.

Target: `[0.2, 0.0005, 0.1]` m; horizontal error: `0.004283595802516061` m. Maximum observed lift: `0.05470966159015031` m; retention dwell: `None` s; settling dwell: `0.5000000000000001` s.

Side-force ranges: `[[0, 40.4032928893428], [0, 40.18235170443263]]` N (includes released zero). Recorded observations: 46; simulation time: 15.030000000001689 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":0.00015917621822639732,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.0002553166311129953},{"target":[0.22,0.015,-0.025],"reachable":true,"residual_m":9.874970525787829e-07,"rejected":false},{"target":[0.22,0.015,-0.025],"measured_error_m":0.0001481924197475294},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":0.0004886333555162877,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.00061597938886591},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":0.00021678522517997907,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.00032202827408805854},{"target":[0.2,0.015,0.1],"reachable":true,"residual_m":0.00048306699895724254,"rejected":false},{"target":[0.2,0.015,0.1],"measured_error_m":0.00039168770331716085},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":0.00047482359181690443,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.0006005272344678924}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"wasm-0","epoch":"so101-fixture","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"wasm-0","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":null},{"action":{"request_id":"wasm-3","epoch":"so101-fixture","expected_revision":1492,"action_id":"close_gripper","parameters":{"position":0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"wasm-3","runtime_revision":2853,"status":"completed","time_s":5.6979999999995945},"completion":null},{"action":{"request_id":"wasm-7","epoch":"so101-fixture","expected_revision":5305,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"wasm-7","runtime_revision":6666,"status":"completed","time_s":13.316000000001116},"completion":null}]
```

Guard faults: `[]`. Failure: none.

Independent final checks: `{'lifted': True, 'positioned': True, 'resting_height': True, 'released': True, 'linear_speed': True, 'angular_speed': True, 'settling_dwell': True}`.

Final object speed: linear `2.7649888644903474e-11` m/s; angular `3.1456202394070204e-10` rad/s.

Full raw commands, receipts and measured samples: [traces/validated-before-schema-check--so101-wasm.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/validated-before-schema-check--so101-wasm.json.gz).

### validated-before-schema-check/variant-a-native.json

Initial object: `[0.21, 0.015, -0.015]` m; final: `[0.21776433654596222, 0.014938798431985367, 0.0836625967338447]` m. Last validated state (not asserted current after a fault): `[0.21776433654596222, 0.014938798431985367, 0.0836625967338447]` m.

Target: `[0.22, 0.0005, 0.08]` m; horizontal error: `0.004291014555380811` m. Maximum observed lift: `0.05520717226071567` m; retention dwell: `0.5` s; settling dwell: `0.5000000000000001` s.

Side-force ranges: `[[0.0, 39.226479741529104], [0.0, 42.00571660079089]]` N (includes released zero). Recorded observations: 751; simulation time: 14.304000000001446 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[10.0,10.0,10.0],"rejected":true},{"target":[0.21,0.07,-0.015],"reachable":true,"residual_m":2.7318043327780134e-05,"rejected":false},{"target":[0.21,0.07,-0.015],"measured_error_m":0.0001450341419386097,"measured_direction_error":0.00067924189250153,"rejected":false},{"target":[0.21,0.07,-0.015],"rejected":true},{"target":[0.21,0.015,-0.015],"reachable":true,"residual_m":1.1713511804545357e-06,"rejected":false},{"target":[0.21,0.015,-0.015],"measured_error_m":0.00013829444242588503,"measured_direction_error":0.0006710917328379945,"rejected":false},{"target":[0.21,0.015,-0.015],"rejected":true},{"target":[0.21,0.07,-0.015],"reachable":true,"residual_m":1.201345482331237e-06,"rejected":false},{"target":[0.21,0.07,-0.015],"measured_error_m":0.00013330060127326998,"measured_direction_error":0.0007595208672954094,"rejected":false},{"target":[0.22,0.07,0.08],"reachable":true,"residual_m":3.249373885904499e-05,"rejected":false},{"target":[0.22,0.07,0.08],"measured_error_m":0.00017689588288517772,"measured_direction_error":0.0008507904239890423,"rejected":false},{"target":[0.22,0.07,0.08],"rejected":true},{"target":[0.22,0.015,0.08],"reachable":true,"residual_m":0.0004720731028272542,"rejected":false},{"target":[0.22,0.015,0.08],"measured_error_m":0.00033237808465988,"measured_direction_error":0.0008748291319368234,"rejected":false},{"target":[0.22,0.015,0.08],"rejected":true},{"target":[0.22,0.07,0.08],"reachable":true,"residual_m":0.0004443407827132187,"rejected":false},{"target":[0.22,0.07,0.08],"measured_error_m":0.0005821855061684872,"measured_direction_error":0.000745586812058836,"rejected":false}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"ref-9","epoch":"so101-fixture","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-9","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.20000000000000015,"status":"completed","time_s":0.20200000000000015}},{"action":{"request_id":"ref-27","epoch":"so101-fixture","expected_revision":1377,"action_id":"close_gripper","parameters":{"position":0.0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"ref-27","runtime_revision":2738,"status":"completed","time_s":5.46799999999962},"completion":{"action_id":"close_gripper","contact_object":"task_cube","dwell_s":0.19999999999997797,"status":"completed","time_s":5.46799999999962}},{"action":{"request_id":"ref-63","epoch":"so101-fixture","expected_revision":4949,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-63","runtime_revision":6310,"status":"completed","time_s":12.604000000000879},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":12.604000000000879}}]
```

Guard faults: `[]`. Failure: none.

Independent final checks: `{'lifted': True, 'positioned': True, 'resting_height': True, 'released': True, 'linear_speed': True, 'angular_speed': True, 'settling_dwell': True}`.

Final object speed: linear `2.4396991066154957e-16` m/s; angular `1.1772578862205987e-15` rad/s.

Full raw commands, receipts and measured samples: [traces/validated-before-schema-check--variant-a-native.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/validated-before-schema-check--variant-a-native.json.gz).

### validated-before-schema-check/variant-b-native.json

Initial object: `[0.23, 0.015, -0.035]` m; final: `[0.18768576918427948, 0.014938798431985402, 0.09361852585819148]` m. Last validated state (not asserted current after a fault): `[0.18768576918427948, 0.014938798431985402, 0.09361852585819148]` m.

Target: `[0.19, 0.0005, 0.09]` m; horizontal error: `0.004295275736763695` m. Maximum observed lift: `0.05536057227094204` m; retention dwell: `0.5` s; settling dwell: `0.5000000000000001` s.

Side-force ranges: `[[0.0, 41.36416411167447], [0.0, 42.70052337771683]]` N (includes released zero). Recorded observations: 809; simulation time: 15.430000000001822 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[10.0,10.0,10.0],"rejected":true},{"target":[0.23,0.07,-0.035],"reachable":true,"residual_m":1.903489641775665e-06,"rejected":false},{"target":[0.23,0.07,-0.035],"measured_error_m":0.00014185848773968536,"measured_direction_error":0.0007712203547213318,"rejected":false},{"target":[0.23,0.07,-0.035],"rejected":true},{"target":[0.23,0.015,-0.035],"reachable":true,"residual_m":0.0004764594629350034,"rejected":false},{"target":[0.23,0.015,-0.035],"measured_error_m":0.0006206577266011342,"measured_direction_error":0.0007137046836081549,"rejected":false},{"target":[0.23,0.015,-0.035],"rejected":true},{"target":[0.23,0.07,-0.035],"reachable":true,"residual_m":0.0004556401323277188,"rejected":false},{"target":[0.23,0.07,-0.035],"measured_error_m":0.0006007048705454607,"measured_direction_error":0.0008060853584541232,"rejected":false},{"target":[0.19,0.07,0.09],"reachable":true,"residual_m":0.00039114871308619395,"rejected":false},{"target":[0.19,0.07,0.09],"measured_error_m":0.0004862790130610896,"measured_direction_error":0.0007484888085230516,"rejected":false},{"target":[0.19,0.07,0.09],"rejected":true},{"target":[0.19,0.015,0.09],"reachable":true,"residual_m":1.0762422421579484e-06,"rejected":false},{"target":[0.19,0.015,0.09],"measured_error_m":0.0001382702530370387,"measured_direction_error":0.0006714449637220467,"rejected":false},{"target":[0.19,0.015,0.09],"rejected":true},{"target":[0.19,0.07,0.09],"reachable":true,"residual_m":1.107237693548481e-06,"rejected":false},{"target":[0.19,0.07,0.09],"measured_error_m":0.0001249232408898892,"measured_direction_error":0.0007075077987436589,"rejected":false}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"ref-9","epoch":"so101-fixture","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-9","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.20000000000000015,"status":"completed","time_s":0.20200000000000015}},{"action":{"request_id":"ref-27","epoch":"so101-fixture","expected_revision":1632,"action_id":"close_gripper","parameters":{"position":0.0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"ref-27","runtime_revision":2993,"status":"completed","time_s":5.977999999999564},"completion":{"action_id":"close_gripper","contact_object":"task_cube","dwell_s":0.19999999999997797,"status":"completed","time_s":5.977999999999564}},{"action":{"request_id":"ref-63","epoch":"so101-fixture","expected_revision":5491,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-63","runtime_revision":6852,"status":"completed","time_s":13.68800000000124},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":13.68800000000124}}]
```

Guard faults: `[]`. Failure: none.

Independent final checks: `{'lifted': True, 'positioned': True, 'resting_height': True, 'released': True, 'linear_speed': True, 'angular_speed': True, 'settling_dwell': True}`.

Final object speed: linear `2.5023071174555877e-16` m/s; angular `1.0110060202771197e-15` rad/s.

Full raw commands, receipts and measured samples: [traces/validated-before-schema-check--variant-b-native.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/validated-before-schema-check--variant-b-native.json.gz).

### validated-before-scope-parity/gantry-final-native.json

Initial object: `[0.22, 0.015, -0.025]` m; final: `[0.19999021991649737, 0.014960113852889036, 0.10000169461545888]` m. Last validated state (not asserted current after a fault): `[0.19999021991649737, 0.014960113852889036, 0.10000169461545888]` m.

Target: `[0.2, 0.0005, 0.1]` m; horizontal error: `9.925812554748127e-06` m. Maximum observed lift: `0.05276084197218382` m; retention dwell: `0.5` s; settling dwell: `0.5000000000000001` s.

Side-force ranges: `[[0.0, 5.231157841012776], [0.0, 5.249824497044266]]` N (includes released zero). Recorded observations: 821; simulation time: 15.660000000001899 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[10.0,10.0,10.0],"rejected":true},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":1.143935658066018e-08,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.000392394451805716,"measured_direction_error":2.220446049250313e-16,"rejected":false},{"target":[0.22,0.07,-0.025],"rejected":true},{"target":[0.22,0.015,-0.025],"reachable":true,"residual_m":1.860758694002851e-08,"rejected":false},{"target":[0.22,0.015,-0.025],"measured_error_m":0.0003923799637190282,"measured_direction_error":2.220446049250313e-16,"rejected":false},{"target":[0.22,0.015,-0.025],"rejected":true},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":1.9392361993997298e-08,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.00040059461455169143,"measured_direction_error":2.220446049250313e-16,"rejected":false},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":5.063615852725044e-09,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.00040057501601006086,"measured_direction_error":2.220446049250313e-16,"rejected":false},{"target":[0.2,0.07,0.1],"rejected":true},{"target":[0.2,0.015,0.1],"reachable":true,"residual_m":1.859940638310195e-08,"rejected":false},{"target":[0.2,0.015,0.1],"measured_error_m":0.0003904797330175954,"measured_direction_error":2.220446049250313e-16,"rejected":false},{"target":[0.2,0.015,0.1],"rejected":true},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":1.9392362007875086e-08,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.0003924196598907165,"measured_direction_error":2.220446049250313e-16,"rejected":false}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"ref-9","epoch":"gantry","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-9","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.20000000000000015,"status":"completed","time_s":0.20200000000000015}},{"action":{"request_id":"ref-27","epoch":"gantry","expected_revision":2244,"action_id":"close_gripper","parameters":{"position":0.0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"ref-27","runtime_revision":2762,"status":"completed","time_s":5.5159999999996145},"completion":{"action_id":"close_gripper","contact_object":"payload","dwell_s":0.19999999999997797,"status":"completed","time_s":5.5159999999996145}},{"action":{"request_id":"ref-63","epoch":"gantry","expected_revision":6269,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-63","runtime_revision":6787,"status":"completed","time_s":13.558000000001197},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":13.558000000001197}}]
```

Guard faults: `[]`. Failure: none.

Independent final checks: `{'lifted': True, 'positioned': True, 'resting_height': True, 'released': True, 'linear_speed': True, 'angular_speed': True, 'settling_dwell': True}`.

Final object speed: linear `2.582680999068948e-16` m/s; angular `4.8734135942657e-16` rad/s.

Full raw commands, receipts and measured samples: [traces/validated-before-scope-parity--gantry-final-native.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/validated-before-scope-parity--gantry-final-native.json.gz).

### validated-before-scope-parity/gantry-wasm.json

Initial object: `[0.22, 0.015, -0.025]` m; final: `[0.19999999980099684, 0.01496011385288903, 0.10000047041629614]` m. Last validated state (not asserted current after a fault): `[0.19999999980099684, 0.01496011385288903, 0.10000047041629614]` m.

Target: `[0.2, 0.0005, 0.1]` m; horizontal error: `4.704163382316474e-07` m. Maximum observed lift: `0.052513618077302676` m; retention dwell: `None` s; settling dwell: `0.5000000000000001` s.

Side-force ranges: `[[0, 5.000000020004925], [0, 5.0000000209500275]]` N (includes released zero). Recorded observations: 46; simulation time: 15.660000000001899 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":1.143935658066018e-08,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.000392394451805716},{"target":[0.22,0.015,-0.025],"reachable":true,"residual_m":1.860758694002851e-08,"rejected":false},{"target":[0.22,0.015,-0.025],"measured_error_m":0.0003923799637190282},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":1.9392361993997298e-08,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.00040059461455169143},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":5.063615852725044e-09,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.0004005750160695928},{"target":[0.2,0.015,0.1],"reachable":true,"residual_m":1.859940638310195e-08,"rejected":false},{"target":[0.2,0.015,0.1],"measured_error_m":0.0003902380905702451},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":1.9392362007875086e-08,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.0003924196598907165}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"wasm-0","epoch":"gantry","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"wasm-0","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":null},{"action":{"request_id":"wasm-3","epoch":"gantry","expected_revision":2244,"action_id":"close_gripper","parameters":{"position":0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"wasm-3","runtime_revision":2762,"status":"completed","time_s":5.5159999999996145},"completion":null},{"action":{"request_id":"wasm-7","epoch":"gantry","expected_revision":6269,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"wasm-7","runtime_revision":6787,"status":"completed","time_s":13.558000000001197},"completion":null}]
```

Guard faults: `[]`. Failure: none.

Independent final checks: `{'lifted': True, 'positioned': True, 'resting_height': True, 'released': True, 'linear_speed': True, 'angular_speed': True, 'settling_dwell': True}`.

Final object speed: linear `1.4319930746678422e-10` m/s; angular `1.292986328605434e-08` rad/s.

Full raw commands, receipts and measured samples: [traces/validated-before-scope-parity--gantry-wasm.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/validated-before-scope-parity--gantry-wasm.json.gz).

### validated-before-scope-parity/generic-native.json

Initial object: `[0.22, 0.015, -0.025]` m; final: `[0.1974448239338465, 0.014938798431985369, 0.10344820957255835]` m. Last validated state (not asserted current after a fault): `[0.1974448239338465, 0.014938798431985369, 0.10344820957255835]` m.

Target: `[0.2, 0.0005, 0.1]` m; horizontal error: `0.004291744864891989` m. Maximum observed lift: `0.054539494999582855` m; retention dwell: `0.5` s; settling dwell: `0.5000000000000001` s.

Side-force ranges: `[[0.0, 39.296060929653606], [0.0, 42.035572047042]]` N (includes released zero). Recorded observations: 788; simulation time: 15.030000000001689 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[10.0,10.0,10.0],"rejected":true},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":0.00015917621818307292,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.0002553166310786211,"measured_direction_error":0.0007104145528434117,"rejected":false},{"target":[0.22,0.07,-0.025],"rejected":true},{"target":[0.22,0.015,-0.025],"reachable":true,"residual_m":9.874970523229273e-07,"rejected":false},{"target":[0.22,0.015,-0.025],"measured_error_m":0.0001481924197514621,"measured_direction_error":0.0007128627883687445,"rejected":false},{"target":[0.22,0.015,-0.025],"rejected":true},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":0.0004875056887982008,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.0006148652601648044,"measured_direction_error":0.0007651683697996862,"rejected":false},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":0.0002167857712305106,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.0003220308684429313,"measured_direction_error":0.0008048728266531659,"rejected":false},{"target":[0.2,0.07,0.1],"rejected":true},{"target":[0.2,0.015,0.1],"reachable":true,"residual_m":0.00048306707991501585,"rejected":false},{"target":[0.2,0.015,0.1],"measured_error_m":0.00036708130634965653,"measured_direction_error":0.0007847257833440044,"rejected":false},{"target":[0.2,0.015,0.1],"rejected":true},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":0.00047482463491735577,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.0006005282530964912,"measured_direction_error":0.0007177493976851188,"rejected":false}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"ref-9","epoch":"so101-fixture","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-9","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.20000000000000015,"status":"completed","time_s":0.20200000000000015}},{"action":{"request_id":"ref-27","epoch":"so101-fixture","expected_revision":1492,"action_id":"close_gripper","parameters":{"position":0.0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"ref-27","runtime_revision":2853,"status":"completed","time_s":5.6979999999995945},"completion":{"action_id":"close_gripper","contact_object":"task_cube","dwell_s":0.19999999999997797,"status":"completed","time_s":5.6979999999995945}},{"action":{"request_id":"ref-63","epoch":"so101-fixture","expected_revision":5305,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-63","runtime_revision":6666,"status":"completed","time_s":13.316000000001116},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":13.316000000001116}}]
```

Guard faults: `[]`. Failure: none.

Independent final checks: `{'lifted': True, 'positioned': True, 'resting_height': True, 'released': True, 'linear_speed': True, 'angular_speed': True, 'settling_dwell': True}`.

Final object speed: linear `2.434588440218935e-16` m/s; angular `7.772390676531855e-16` rad/s.

Full raw commands, receipts and measured samples: [traces/validated-before-scope-parity--generic-native.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/validated-before-scope-parity--generic-native.json.gz).

### validated-before-scope-parity/so101-wasm.json

Initial object: `[0.22, 0.015, -0.025]` m; final: `[0.19737689921499263, 0.014938798431985381, 0.10338652259272353]` m. Last validated state (not asserted current after a fault): `[0.19737689921499263, 0.014938798431985381, 0.10338652259272353]` m.

Target: `[0.2, 0.0005, 0.1]` m; horizontal error: `0.004283595802516061` m. Maximum observed lift: `0.05470966159015031` m; retention dwell: `None` s; settling dwell: `0.5000000000000001` s.

Side-force ranges: `[[0, 40.4032928893428], [0, 40.18235170443263]]` N (includes released zero). Recorded observations: 46; simulation time: 15.030000000001689 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":0.00015917621822639732,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.0002553166311129953},{"target":[0.22,0.015,-0.025],"reachable":true,"residual_m":9.874970525787829e-07,"rejected":false},{"target":[0.22,0.015,-0.025],"measured_error_m":0.0001481924197475294},{"target":[0.22,0.07,-0.025],"reachable":true,"residual_m":0.0004886333555162877,"rejected":false},{"target":[0.22,0.07,-0.025],"measured_error_m":0.00061597938886591},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":0.00021678522517997907,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.00032202827408805854},{"target":[0.2,0.015,0.1],"reachable":true,"residual_m":0.00048306699895724254,"rejected":false},{"target":[0.2,0.015,0.1],"measured_error_m":0.00039168770331716085},{"target":[0.2,0.07,0.1],"reachable":true,"residual_m":0.00047482359181690443,"rejected":false},{"target":[0.2,0.07,0.1],"measured_error_m":0.0006005272344678924}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"wasm-0","epoch":"so101-fixture","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"wasm-0","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":null},{"action":{"request_id":"wasm-3","epoch":"so101-fixture","expected_revision":1492,"action_id":"close_gripper","parameters":{"position":0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"wasm-3","runtime_revision":2853,"status":"completed","time_s":5.6979999999995945},"completion":null},{"action":{"request_id":"wasm-7","epoch":"so101-fixture","expected_revision":5305,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"wasm-7","runtime_revision":6666,"status":"completed","time_s":13.316000000001116},"completion":null}]
```

Guard faults: `[]`. Failure: none.

Independent final checks: `{'lifted': True, 'positioned': True, 'resting_height': True, 'released': True, 'linear_speed': True, 'angular_speed': True, 'settling_dwell': True}`.

Final object speed: linear `2.7649888644903474e-11` m/s; angular `3.1456202394070204e-10` rad/s.

Full raw commands, receipts and measured samples: [traces/validated-before-scope-parity--so101-wasm.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/validated-before-scope-parity--so101-wasm.json.gz).

### validated-before-scope-parity/variant-a-native.json

Initial object: `[0.21, 0.015, -0.015]` m; final: `[0.21776433654596222, 0.014938798431985367, 0.0836625967338447]` m. Last validated state (not asserted current after a fault): `[0.21776433654596222, 0.014938798431985367, 0.0836625967338447]` m.

Target: `[0.22, 0.0005, 0.08]` m; horizontal error: `0.004291014555380811` m. Maximum observed lift: `0.05520717226071567` m; retention dwell: `0.5` s; settling dwell: `0.5000000000000001` s.

Side-force ranges: `[[0.0, 39.226479741529104], [0.0, 42.00571660079089]]` N (includes released zero). Recorded observations: 751; simulation time: 14.304000000001446 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[10.0,10.0,10.0],"rejected":true},{"target":[0.21,0.07,-0.015],"reachable":true,"residual_m":2.7318043327780134e-05,"rejected":false},{"target":[0.21,0.07,-0.015],"measured_error_m":0.0001450341419386097,"measured_direction_error":0.00067924189250153,"rejected":false},{"target":[0.21,0.07,-0.015],"rejected":true},{"target":[0.21,0.015,-0.015],"reachable":true,"residual_m":1.1713511804545357e-06,"rejected":false},{"target":[0.21,0.015,-0.015],"measured_error_m":0.00013829444242588503,"measured_direction_error":0.0006710917328379945,"rejected":false},{"target":[0.21,0.015,-0.015],"rejected":true},{"target":[0.21,0.07,-0.015],"reachable":true,"residual_m":1.201345482331237e-06,"rejected":false},{"target":[0.21,0.07,-0.015],"measured_error_m":0.00013330060127326998,"measured_direction_error":0.0007595208672954094,"rejected":false},{"target":[0.22,0.07,0.08],"reachable":true,"residual_m":3.249373885904499e-05,"rejected":false},{"target":[0.22,0.07,0.08],"measured_error_m":0.00017689588288517772,"measured_direction_error":0.0008507904239890423,"rejected":false},{"target":[0.22,0.07,0.08],"rejected":true},{"target":[0.22,0.015,0.08],"reachable":true,"residual_m":0.0004720731028272542,"rejected":false},{"target":[0.22,0.015,0.08],"measured_error_m":0.00033237808465988,"measured_direction_error":0.0008748291319368234,"rejected":false},{"target":[0.22,0.015,0.08],"rejected":true},{"target":[0.22,0.07,0.08],"reachable":true,"residual_m":0.0004443407827132187,"rejected":false},{"target":[0.22,0.07,0.08],"measured_error_m":0.0005821855061684872,"measured_direction_error":0.000745586812058836,"rejected":false}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"ref-9","epoch":"so101-fixture","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-9","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.20000000000000015,"status":"completed","time_s":0.20200000000000015}},{"action":{"request_id":"ref-27","epoch":"so101-fixture","expected_revision":1377,"action_id":"close_gripper","parameters":{"position":0.0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"ref-27","runtime_revision":2738,"status":"completed","time_s":5.46799999999962},"completion":{"action_id":"close_gripper","contact_object":"task_cube","dwell_s":0.19999999999997797,"status":"completed","time_s":5.46799999999962}},{"action":{"request_id":"ref-63","epoch":"so101-fixture","expected_revision":4949,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-63","runtime_revision":6310,"status":"completed","time_s":12.604000000000879},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":12.604000000000879}}]
```

Guard faults: `[]`. Failure: none.

Independent final checks: `{'lifted': True, 'positioned': True, 'resting_height': True, 'released': True, 'linear_speed': True, 'angular_speed': True, 'settling_dwell': True}`.

Final object speed: linear `2.4396991066154957e-16` m/s; angular `1.1772578862205987e-15` rad/s.

Full raw commands, receipts and measured samples: [traces/validated-before-scope-parity--variant-a-native.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/validated-before-scope-parity--variant-a-native.json.gz).

### validated-before-scope-parity/variant-b-native.json

Initial object: `[0.23, 0.015, -0.035]` m; final: `[0.18768576918427948, 0.014938798431985402, 0.09361852585819148]` m. Last validated state (not asserted current after a fault): `[0.18768576918427948, 0.014938798431985402, 0.09361852585819148]` m.

Target: `[0.19, 0.0005, 0.09]` m; horizontal error: `0.004295275736763695` m. Maximum observed lift: `0.05536057227094204` m; retention dwell: `0.5` s; settling dwell: `0.5000000000000001` s.

Side-force ranges: `[[0.0, 41.36416411167447], [0.0, 42.70052337771683]]` N (includes released zero). Recorded observations: 809; simulation time: 15.430000000001822 s.

IK target/convergence/error records (m; full joint solutions in machine-readable evidence):
```json
[{"target":[10.0,10.0,10.0],"rejected":true},{"target":[0.23,0.07,-0.035],"reachable":true,"residual_m":1.903489641775665e-06,"rejected":false},{"target":[0.23,0.07,-0.035],"measured_error_m":0.00014185848773968536,"measured_direction_error":0.0007712203547213318,"rejected":false},{"target":[0.23,0.07,-0.035],"rejected":true},{"target":[0.23,0.015,-0.035],"reachable":true,"residual_m":0.0004764594629350034,"rejected":false},{"target":[0.23,0.015,-0.035],"measured_error_m":0.0006206577266011342,"measured_direction_error":0.0007137046836081549,"rejected":false},{"target":[0.23,0.015,-0.035],"rejected":true},{"target":[0.23,0.07,-0.035],"reachable":true,"residual_m":0.0004556401323277188,"rejected":false},{"target":[0.23,0.07,-0.035],"measured_error_m":0.0006007048705454607,"measured_direction_error":0.0008060853584541232,"rejected":false},{"target":[0.19,0.07,0.09],"reachable":true,"residual_m":0.00039114871308619395,"rejected":false},{"target":[0.19,0.07,0.09],"measured_error_m":0.0004862790130610896,"measured_direction_error":0.0007484888085230516,"rejected":false},{"target":[0.19,0.07,0.09],"rejected":true},{"target":[0.19,0.015,0.09],"reachable":true,"residual_m":1.0762422421579484e-06,"rejected":false},{"target":[0.19,0.015,0.09],"measured_error_m":0.0001382702530370387,"measured_direction_error":0.0006714449637220467,"rejected":false},{"target":[0.19,0.015,0.09],"rejected":true},{"target":[0.19,0.07,0.09],"reachable":true,"residual_m":1.107237693548481e-06,"rejected":false},{"target":[0.19,0.07,0.09],"measured_error_m":0.0001249232408898892,"measured_direction_error":0.0007075077987436589,"rejected":false}]
```

Gripper commands/completion:
```json
[{"action":{"request_id":"ref-9","epoch":"so101-fixture","expected_revision":0,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-9","runtime_revision":102,"status":"completed","time_s":0.20200000000000015},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.20000000000000015,"status":"completed","time_s":0.20200000000000015}},{"action":{"request_id":"ref-27","epoch":"so101-fixture","expected_revision":1632,"action_id":"close_gripper","parameters":{"position":0.0}},"receipt":{"action_id":"close_gripper","error":null,"feedback_valid":true,"request_id":"ref-27","runtime_revision":2993,"status":"completed","time_s":5.977999999999564},"completion":{"action_id":"close_gripper","contact_object":"task_cube","dwell_s":0.19999999999997797,"status":"completed","time_s":5.977999999999564}},{"action":{"request_id":"ref-63","epoch":"so101-fixture","expected_revision":5491,"action_id":"open_gripper","parameters":{}},"receipt":{"action_id":"open_gripper","error":null,"feedback_valid":true,"request_id":"ref-63","runtime_revision":6852,"status":"completed","time_s":13.68800000000124},"completion":{"action_id":"open_gripper","contact_object":null,"dwell_s":0.2000000000000668,"status":"completed","time_s":13.68800000000124}}]
```

Guard faults: `[]`. Failure: none.

Independent final checks: `{'lifted': True, 'positioned': True, 'resting_height': True, 'released': True, 'linear_speed': True, 'angular_speed': True, 'settling_dwell': True}`.

Final object speed: linear `2.5023071174555877e-16` m/s; angular `1.0110060202771197e-15` rad/s.

Full raw commands, receipts and measured samples: [traces/validated-before-scope-parity--variant-b-native.json.gz](https://github.com/Mapped-Assembly/FormaRust/blob/feat/embodied-p3-manipulation/evidence/embodied-manipulation/traces/validated-before-scope-parity--variant-b-native.json.gz).

## Failure analysis and limitations

All attempts are included. The unmodified branch failed asset loading before motion. The first gantry orientation was incompatible with its fixed tool direction and was rejected by IK. The initial 20 N gantry finger force caused penetration guard faults during transport; reducing the fixture's actuator force limit to 5 N addresses over-compression without changing the 3 mm guard, contact/friction models, or payload. The failed 80/40 mm/s attempts are retained.

The initial browser implementation reserialized pinned JSON and changed integral floats, invalidating hashes. Passing the original pinned bytes fixes this without relaxing pin verification.

SO-101 fixture joint names, neutral posture, jaw envelopes and tabletop task coordinates remain fixture declarations. The IK solver has no SO-101 names, lengths or task coordinates; its fixed numeric tolerances and orientation residual weighting are generic solver tuning. The second manipulator uses three prismatic axes rather than a five-revolute-joint arm. It is a synthetic gantry, not a second hardware calibration.

Paths are joint-interpolated, not certified collision-free or Cartesian straight-line paths. The solver constrains tool-Z direction, not full six-DOF orientation. Local failure is not a proof of unreachable geometry. Jaw asset envelopes remain provisional and are not used for IK or collision detection: compiled MuJoCo geometry supplies the actual contacts. Grasp retention is verified for these trials, not guaranteed for arbitrary objects.

The browser exposes shared solver + package dispatch rather than the native convenience `move_end_effector` envelope/cache. Both execute through the same Rust core. No welds, attachments, teleports or live pose mutation were used. The scripted reference sequence lives only in test clients.

## Reproduction

See `docs/embodied-manipulation.md` for pinned asset acquisition and commands. Native: MuJoCo 3.3.7; WASM: MuJoCo 4.1.0; Rust 1.95.0. Prepare assets, build `forma-service --features mujoco`, run the Python reference client. Build browser bindings and run `scripts/test-manipulation-wasm.mjs` against the same fixtures. Use the variant placement arguments documented there. No API credentials are needed.

Large uncompressed traces and downloaded mesh assets remain outside the repository. Published gzip traces are lossless; their uncompressed SHA-256 hashes are in `summary.json`.

## Build, regressions, and files changed

Native/WASM builds, real native/WASM execution regressions, workspace tests, formatting, workspace clippy and MuJoCo-feature clippy passed. Build/test logs are under `logs/final/`.

- `bindings/browser/index.js`
- `crates/forma-core/src/execution.rs`
- `crates/forma-core/src/ik.rs`
- `crates/forma-core/src/lib.rs`
- `crates/forma-core/src/observation.rs`
- `crates/forma-core/src/physics.rs`
- `crates/forma-core/tests/bilateral-contact.rs`
- `crates/forma-core/tests/physics.rs`
- `crates/forma-service/src/physics.rs`
- `crates/forma-wasm/src/lib.rs`
- `docs/embodied-manipulation.md`
- `scripts/prepare-gantry-manipulation.py`
- `scripts/prepare-so101-manipulation.py`
- `scripts/render-manipulation-evidence.py`
- `scripts/report-manipulation-evidence.py`
- `scripts/test-manipulation-authorization.mjs`
- `scripts/test-manipulation-wasm.mjs`
- `scripts/test-so101-manipulation.py`

## Recorded-state visualization

The GIF replays measured joint and free-body poses in a separate renderer, with timestamps. No interpolated states or simulated successes are generated by the renderer.

![Recorded SO-101 manipulation](https://github.com/Mapped-Assembly/FormaRust/raw/refs/heads/feat/embodied-p3-manipulation/evidence/embodied-manipulation/so101-recorded.gif)

## CI snapshot

```json
{
  "previous_implementation": {
    "sha": "97f4f9a3eae5e42f38dbfe237dd0059ef8249a1d",
    "checks": {
      "value": [
        {
          "link": "https://github.com/Mapped-Assembly/FormaRust/actions/runs/48449795848/job/148822768324",
          "name": "authoring",
          "state": "SUCCESS"
        },
        {
          "link": "https://github.com/Mapped-Assembly/FormaRust/actions/runs/48449795951/job/148822768295",
          "name": "native (windows-latest)",
          "state": "SUCCESS"
        },
        {
          "link": "https://github.com/Mapped-Assembly/FormaRust/actions/runs/48449795773/job/148822768469",
          "name": "installed",
          "state": "IN_PROGRESS"
        },
        {
          "link": "https://github.com/Mapped-Assembly/FormaRust/actions/runs/48449795951/job/148822768599",
          "name": "native (ubuntu-latest)",
          "state": "SUCCESS"
        },
        {
          "link": "https://github.com/Mapped-Assembly/FormaRust/actions/runs/48449795687/job/148822767439",
          "name": "validate",
          "state": "SUCCESS"
        },
        {
          "link": "https://github.com/Mapped-Assembly/FormaRust/actions/runs/48449796019/job/148822768899",
          "name": "physics",
          "state": "SUCCESS"
        },
        {
          "link": "https://github.com/Mapped-Assembly/FormaRust/actions/runs/48449788163/job/148822742067",
          "name": "authoring",
          "state": "SUCCESS"
        },
        {
          "link": "https://github.com/Mapped-Assembly/FormaRust/actions/runs/48449788134/job/148822741732",
          "name": "validate",
          "state": "SUCCESS"
        },
        {
          "link": "https://github.com/Mapped-Assembly/FormaRust/actions/runs/48449787920/job/148822741925",
          "name": "physics",
          "state": "SUCCESS"
        }
      ],
      "Count": 9
    }
  },
  "final_implementation": {
    "sha": "1b14c995845849072d55e5c1feaea78874ae5d1c",
    "checks": {
      "value": [
        {
          "link": "https://github.com/Mapped-Assembly/FormaRust/actions/runs/48451232958/job/148827675473",
          "name": "installed",
          "state": "IN_PROGRESS"
        },
        {
          "link": "https://github.com/Mapped-Assembly/FormaRust/actions/runs/48451232983/job/148827674631",
          "name": "native (ubuntu-latest)",
          "state": "IN_PROGRESS"
        },
        {
          "link": "https://github.com/Mapped-Assembly/FormaRust/actions/runs/48451232973/job/148827674686",
          "name": "authoring",
          "state": "IN_PROGRESS"
        },
        {
          "link": "https://github.com/Mapped-Assembly/FormaRust/actions/runs/48451232909/job/148827674720",
          "name": "validate",
          "state": "IN_PROGRESS"
        },
        {
          "link": "https://github.com/Mapped-Assembly/FormaRust/actions/runs/48451232999/job/148827674830",
          "name": "physics",
          "state": "IN_PROGRESS"
        },
        {
          "link": "https://github.com/Mapped-Assembly/FormaRust/actions/runs/48451232983/job/148827675197",
          "name": "native (windows-latest)",
          "state": "IN_PROGRESS"
        },
        {
          "link": "https://github.com/Mapped-Assembly/FormaRust/actions/runs/48451223047/job/148827642426",
          "name": "authoring",
          "state": "IN_PROGRESS"
        },
        {
          "link": "https://github.com/Mapped-Assembly/FormaRust/actions/runs/48451223165/job/148827643016",
          "name": "physics",
          "state": "IN_PROGRESS"
        },
        {
          "link": "https://github.com/Mapped-Assembly/FormaRust/actions/runs/48451223149/job/148827643070",
          "name": "validate",
          "state": "SUCCESS"
        }
      ],
      "Count": 9
    }
  }
}
```
