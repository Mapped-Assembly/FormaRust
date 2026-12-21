# P5.3 V3 — persistent grasp validation

Tested implementation: `0089da93bfb572d20f5c3530faa02b820f8dca5c`. No paid inference or provider calls.

## Review finding

V3 improves retention over V2, but does **not** solve the original eight grasp failures:

| Host | V1 retained / 21 | V2 retained / 21 | V3 retained / 21 | V3 retained original failures / 8 |
|---|---:|---:|---:|---:|
| Native | 13 | 13 | 14 | 2 |
| WASM | 12 | 11 | 13 | 1 |

V3 restores native reference-5105 and WASM references 5105/5107 retention. All eleven references 5101–5111 retain on both hosts. The XYZ gantry also retains on both hosts.
Reference-5112 now ends with a **terminal controller release-deadline failure** on both hosts, rather than a completed weak closure that fails to lift; this is a closure regression and remains in the results.
WASM failure-5111 remains a recoverable closure timeout. None of the V3 benchmark cases hits a terminal physical guard fault, but that does not mean all grasps succeed.
The other failed lifts are physically unsuccessful even when the arm action completes. Keep the PR draft for review.


## Outcomes

Closure, physical lift, retained lift, controller loss and terminal faults are distinct outcomes.

| Host / generation / subset | N | Closure status | Terminal physical / controller faults | Lifts | Retained | Loss latched |
|---|---:|---|---|---:|---:|---:|
| native-v1 / all | 21 | {'faulted': 8, 'completed': 13} | 8 / 0 | 13 | 13 | 0 |
| native-v1 / original_failures | 8 | {'faulted': 8} | 8 / 0 | 0 | 0 | 0 |
| native-v1 / references | 12 | {'completed': 12} | 0 / 0 | 12 | 12 | 0 |
| native-v1 / gantry | 1 | {'completed': 1} | 0 / 0 | 1 | 1 | 0 |
| native-v1 / held_out | 18 | {'faulted': 6, 'completed': 12} | 6 / 0 | 12 | 12 | 0 |
| native-v2 / all | 21 | {'completed': 21} | 1 / 0 | 14 | 13 | 0 |
| native-v2 / original_failures | 8 | {'completed': 8} | 0 / 0 | 2 | 2 | 0 |
| native-v2 / references | 12 | {'completed': 12} | 1 / 0 | 11 | 10 | 0 |
| native-v2 / gantry | 1 | {'completed': 1} | 0 / 0 | 1 | 1 | 0 |
| native-v2 / held_out | 18 | {'completed': 18} | 1 / 0 | 13 | 12 | 0 |
| native-v3 / all | 21 | {'completed': 20, 'faulted': 1} | 0 / 1 | 14 | 14 | 6 |
| native-v3 / original_failures | 8 | {'completed': 8} | 0 / 0 | 2 | 2 | 6 |
| native-v3 / references | 12 | {'completed': 11, 'faulted': 1} | 0 / 1 | 11 | 11 | 0 |
| native-v3 / gantry | 1 | {'completed': 1} | 0 / 0 | 1 | 1 | 0 |
| native-v3 / held_out | 18 | {'completed': 17, 'faulted': 1} | 0 / 1 | 13 | 13 | 4 |
| wasm-v1 / all | 21 | {'faulted': 9, 'completed': 12} | 9 / 0 | 12 | 12 | 0 |
| wasm-v1 / original_failures | 8 | {'faulted': 8} | 8 / 0 | 0 | 0 | 0 |
| wasm-v1 / references | 12 | {'completed': 11, 'faulted': 1} | 1 / 0 | 11 | 11 | 0 |
| wasm-v1 / gantry | 1 | {'completed': 1} | 0 / 0 | 1 | 1 | 0 |
| wasm-v1 / held_out | 18 | {'faulted': 7, 'completed': 11} | 7 / 0 | 11 | 11 | 0 |
| wasm-v2 / all | 21 | {'completed': 20, 'timed_out': 1} | 3 / 0 | 13 | 11 | 0 |
| wasm-v2 / original_failures | 8 | {'completed': 7, 'timed_out': 1} | 1 / 0 | 1 | 1 | 0 |
| wasm-v2 / references | 12 | {'completed': 12} | 2 / 0 | 11 | 9 | 0 |
| wasm-v2 / gantry | 1 | {'completed': 1} | 0 / 0 | 1 | 1 | 0 |
| wasm-v2 / held_out | 18 | {'completed': 17, 'timed_out': 1} | 3 / 0 | 12 | 10 | 0 |
| wasm-v3 / all | 21 | {'completed': 19, 'timed_out': 1, 'faulted': 1} | 0 / 1 | 13 | 13 | 6 |
| wasm-v3 / original_failures | 8 | {'completed': 7, 'timed_out': 1} | 0 / 0 | 1 | 1 | 6 |
| wasm-v3 / references | 12 | {'completed': 11, 'faulted': 1} | 0 / 1 | 11 | 11 | 0 |
| wasm-v3 / gantry | 1 | {'completed': 1} | 0 / 0 | 1 | 1 | 0 |
| wasm-v3 / held_out | 18 | {'completed': 16, 'timed_out': 1, 'faulted': 1} | 0 / 1 | 12 | 12 | 4 |

## Selection and interpretation

Selected `hold-2n` using the predeclared rule: Native tuning only: most retained lifts, then fewest terminal faults across all phases, then most closures, then lexical policy name.

Tuning scores (negative retained lifts, terminal faults, negative closures, name): `{'hold-2n': [-1, 0, -3, 'hold-2n'], 'hold-5n': [-1, 2, -1, 'hold-5n']}`.

Tuning cases are failure-5101, failure-5107 and reference-5102. All other 18 configurations are held out for this selection. These benchmarks have historical results; held out does not mean previously unseen. Both tuning policies and all unsuccessful outcomes are retained.

V1 has fixed-target closure; V2 uses the prior 15 N contact-aware closure with no persistent hold; V3 uses the same closure maximum/rates plus the selected hold minimum. Slip warning/loss: 2/8 mm and 10/30 degrees; loss dwell 0.1 s. The reference is the first body of the package's first jaw group. This is fixture policy, not robot-specific runtime logic.

The protocol commands TCP +50 mm in scene Y, requires payload rise ≥30 mm, waits 1 s and requires retained rise ≥30 mm with height change ≤10 mm. A completed arm action alone is not a successful lift.

## Persistent state and regression checks

Native and WASM observations expose `grasp_hold`; Goose observe passes it through and get_contacts includes it explicitly. It reports measured relative translation/rotation, jaw forces, latched loss, cumulative peaks and actual control-response counts. `stable_grasp_verified` remains false: controller holding does not certify the task.

Dedicated controller tests cover force tightening during movement, overload unloading during waiting, translational and rotational warnings/loss, common rigid rotation, missing telemetry, malformed rotations, interrupted-contact recovery, explicit release, regrasp and terminal-fault stop. Goose has a regression for preserving latched loss and unknown evidence without a motion call.

Both-host real gantry probes verify explicit release/regrasp, matched preview isolation, and direct/matched empty-space timeout unloading. Synthetic telemetry tests are controller tests, not claimed as physical perturbation experiments.

## Measurement semantics

Closure force/penetration peaks are recorded every physics step, including rejected terminal samples. Independent postclosure slip uses payload pose relative to measured TCP, baseline at closure completion: native accepted observations at 20 ms, WASM diagnostic steps at 2 ms (including the final rejected sample). Rotation is the SO(3) geodesic angle, translation the relative-vector norm. Missing slip values mean no completed closure, not zero slip. V3 additionally reports every-accepted-step controller-reference peaks; its jaw-body reference differs from the TCP metric.

Force thresholds are feedback thresholds, not instantaneous force caps. V3 regulation continues through arm movement and idle waits. Missing telemetry unloads and eventually latches loss; latched loss prevents renewed tightening. Explicit gripper commands clear the old grasp and regrasp establishes a new baseline. Terminal faults stop simulation; retained last controls are not a hardware de-energization guarantee.

Physical files, masses, force limits, solver settings and constraints were verified unchanged against the restored content-addressed V2 evidence inputs. Native MuJoCo 3.3.7 and WASM 4.1.0 are different engines; no cross-host numerical equivalence is claimed.

## Per-case measurements

| Group | Case | Closure | Lift / retention | Any terminal fault | Closure peak N / mm | TCP slip mm / deg | Duration s | Loss | Responses |
|---|---|---|---|---|---|---|---:|---|---|
| native-v1 | failure-5101 | faulted | False / False | True | 14.701 / 3.030 | n/a / n/a | 2.236 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v1 | failure-5104 | faulted | False / False | True | 14.757 / 3.012 | n/a / n/a | 2.248 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v1 | failure-5105 | faulted | False / False | True | 9.441 / 3.016 | n/a / n/a | 2.466 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v1 | failure-5107 | faulted | False / False | True | 14.659 / 3.036 | n/a / n/a | 2.238 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v1 | failure-5108 | faulted | False / False | True | 24.097 / 3.022 | n/a / n/a | 2.236 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v1 | failure-5109 | faulted | False / False | True | 13.658 / 3.001 | n/a / n/a | 2.236 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v1 | failure-5110 | faulted | False / False | True | 14.885 / 3.015 | n/a / n/a | 2.242 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v1 | failure-5111 | faulted | False / False | True | 47.381 / 3.024 | n/a / n/a | 2.716 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v1 | reference-5101 | completed | True / True | False | 42.632 / 2.022 | 0.136 / 1.523 | 4.656 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v1 | reference-5102 | completed | True / True | False | 42.281 / 2.024 | 0.122 / 0.921 | 4.688 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v1 | reference-5103 | completed | True / True | False | 42.067 / 1.993 | 0.099 / 0.923 | 4.670 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v1 | reference-5104 | completed | True / True | False | 41.932 / 2.118 | 0.101 / 2.144 | 4.668 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v1 | reference-5105 | completed | True / True | False | 36.450 / 2.197 | 0.716 / 11.267 | 4.634 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v1 | reference-5106 | completed | True / True | False | 42.586 / 1.713 | 0.104 / 0.901 | 4.668 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v1 | reference-5107 | completed | True / True | False | 39.261 / 2.188 | 0.576 / 8.978 | 4.672 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v1 | reference-5108 | completed | True / True | False | 42.820 / 2.024 | 0.135 / 3.646 | 4.648 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v1 | reference-5109 | completed | True / True | False | 42.053 / 2.021 | 0.097 / 1.157 | 4.674 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v1 | reference-5110 | completed | True / True | False | 42.048 / 2.019 | 0.106 / 1.147 | 4.682 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v1 | reference-5111 | completed | True / True | False | 43.538 / 1.745 | 0.105 / 1.828 | 4.676 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v1 | reference-5112 | completed | True / True | False | 40.481 / 2.998 | 1.830 / 21.345 | 4.640 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v1 | gantry-reference | completed | True / True | False | 5.000 / 0.570 | 3.766 / 0.013 | 3.504 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v2 | failure-5101 | completed | False / False | False | 12.627 / 2.002 | 51.590 / 15.631 | 8.776 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v2 | failure-5104 | completed | False / False | False | 13.174 / 1.978 | 51.938 / 15.600 | 8.870 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v2 | failure-5105 | completed | False / False | False | 7.091 / 1.868 | 51.777 / 15.674 | 7.670 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v2 | failure-5107 | completed | False / False | False | 11.659 / 1.971 | 52.767 / 22.711 | 8.656 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v2 | failure-5108 | completed | True / True | False | 15.285 / 1.974 | 0.761 / 2.963 | 7.710 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v2 | failure-5109 | completed | False / False | False | 8.766 / 1.964 | 51.195 / 12.938 | 8.038 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v2 | failure-5110 | completed | False / False | False | 13.447 / 1.993 | 51.807 / 15.344 | 8.844 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v2 | failure-5111 | completed | True / True | False | 19.448 / 1.971 | 0.904 / 1.891 | 7.458 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v2 | reference-5101 | completed | True / True | False | 5.774 / 0.812 | 0.194 / 1.073 | 7.592 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v2 | reference-5102 | completed | True / True | False | 6.646 / 0.890 | 0.179 / 0.678 | 7.630 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v2 | reference-5103 | completed | True / True | False | 6.490 / 0.858 | 0.148 / 0.617 | 7.608 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v2 | reference-5104 | completed | True / True | False | 6.360 / 0.846 | 0.264 / 1.599 | 7.588 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v2 | reference-5105 | completed | True / False | True | 8.566 / 1.055 | 0.255 / 1.766 | 6.640 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v2 | reference-5106 | completed | True / True | False | 9.115 / 0.865 | 0.233 / 0.573 | 7.772 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v2 | reference-5107 | completed | True / True | False | 11.951 / 1.410 | 0.486 / 3.772 | 7.608 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v2 | reference-5108 | completed | True / True | False | 8.077 / 0.906 | 0.466 / 2.120 | 7.572 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v2 | reference-5109 | completed | True / True | False | 6.479 / 0.855 | 0.150 / 0.729 | 7.608 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v2 | reference-5110 | completed | True / True | False | 6.519 / 0.859 | 0.150 / 0.699 | 7.618 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v2 | reference-5111 | completed | True / True | False | 13.766 / 0.977 | 0.190 / 1.740 | 7.444 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v2 | reference-5112 | completed | False / False | False | 0.367 / 0.247 | 50.062 / 7.746 | 6.938 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v2 | gantry-reference | completed | True / True | False | 0.258 / 0.064 | 8.641 / 0.003 | 3.518 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v3 | failure-5101 | completed | False / False | False | 12.627 / 2.002 | 51.716 / 16.634 | 8.892 | True | {'hold': 6, 'tighten': 7, 'unload': 0, 'freeze': 926} |
| native-v3 | failure-5104 | completed | False / False | False | 13.174 / 1.978 | 52.103 / 16.275 | 8.906 | True | {'hold': 6, 'tighten': 6, 'unload': 0, 'freeze': 931} |
| native-v3 | failure-5105 | completed | False / False | False | 7.715 / 1.966 | 53.029 / 27.867 | 8.224 | True | {'hold': 7, 'tighten': 7, 'unload': 0, 'freeze': 917} |
| native-v3 | failure-5107 | completed | False / False | False | 11.659 / 1.971 | 52.904 / 23.813 | 8.756 | True | {'hold': 10, 'tighten': 5, 'unload': 0, 'freeze': 929} |
| native-v3 | failure-5108 | completed | True / True | False | 15.285 / 1.974 | 0.732 / 2.653 | 7.800 | False | {'hold': 941, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v3 | failure-5109 | completed | False / False | False | 10.295 / 1.965 | 51.452 / 14.355 | 8.320 | True | {'hold': 6, 'tighten': 6, 'unload': 0, 'freeze': 934} |
| native-v3 | failure-5110 | completed | False / False | False | 13.447 / 1.993 | 52.020 / 16.255 | 8.912 | True | {'hold': 5, 'tighten': 7, 'unload': 0, 'freeze': 936} |
| native-v3 | failure-5111 | completed | True / True | False | 19.448 / 1.971 | 0.698 / 1.407 | 7.512 | False | {'hold': 961, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v3 | reference-5101 | completed | True / True | False | 5.774 / 0.812 | 0.198 / 1.300 | 7.618 | False | {'hold': 968, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v3 | reference-5102 | completed | True / True | False | 6.646 / 0.890 | 0.175 / 0.845 | 7.660 | False | {'hold': 984, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v3 | reference-5103 | completed | True / True | False | 6.490 / 0.858 | 0.133 / 0.812 | 7.638 | False | {'hold': 975, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v3 | reference-5104 | completed | True / True | False | 6.360 / 0.846 | 0.154 / 1.754 | 7.626 | False | {'hold': 974, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v3 | reference-5105 | completed | True / True | False | 8.566 / 1.055 | 0.184 / 2.034 | 12.952 | False | {'hold': 953, 'tighten': 3, 'unload': 0, 'freeze': 0} |
| native-v3 | reference-5106 | completed | True / True | False | 9.115 / 0.865 | 0.168 / 0.427 | 7.818 | False | {'hold': 974, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v3 | reference-5107 | completed | True / True | False | 11.951 / 1.410 | 0.831 / 6.961 | 7.644 | False | {'hold': 948, 'tighten': 28, 'unload': 0, 'freeze': 0} |
| native-v3 | reference-5108 | completed | True / True | False | 8.077 / 0.906 | 0.331 / 3.846 | 7.606 | False | {'hold': 952, 'tighten': 12, 'unload': 0, 'freeze': 0} |
| native-v3 | reference-5109 | completed | True / True | False | 6.479 / 0.855 | 0.137 / 0.941 | 7.638 | False | {'hold': 976, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v3 | reference-5110 | completed | True / True | False | 6.519 / 0.859 | 0.134 / 0.926 | 7.654 | False | {'hold': 981, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v3 | reference-5111 | completed | True / True | False | 14.988 / 0.977 | 0.128 / 1.790 | 7.468 | False | {'hold': 978, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v3 | reference-5112 | faulted | False / False | True | 5.592 / 1.146 | n/a / n/a | 14.000 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| native-v3 | gantry-reference | completed | True / True | False | 2.039 / 0.316 | 4.334 / 0.013 | 3.680 | False | {'hold': 489, 'tighten': 746, 'unload': 0, 'freeze': 0} |
| wasm-v1 | failure-5101 | faulted | False / False | True | 14.245 / 3.039 | n/a / n/a | 2.252 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v1 | failure-5104 | faulted | False / False | True | 15.124 / 3.037 | n/a / n/a | 2.254 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v1 | failure-5105 | faulted | False / False | True | 9.952 / 3.013 | n/a / n/a | 2.424 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v1 | failure-5107 | faulted | False / False | True | 17.179 / 3.013 | n/a / n/a | 2.228 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v1 | failure-5108 | faulted | False / False | True | 24.699 / 3.019 | n/a / n/a | 2.244 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v1 | failure-5109 | faulted | False / False | True | 16.632 / 3.011 | n/a / n/a | 2.242 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v1 | failure-5110 | faulted | False / False | True | 14.666 / 3.010 | n/a / n/a | 2.250 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v1 | failure-5111 | faulted | False / False | True | 24.383 / 3.005 | n/a / n/a | 1.974 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v1 | reference-5101 | completed | True / True | False | 43.622 / 1.649 | 0.099 / 1.751 | 4.656 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v1 | reference-5102 | completed | True / True | False | 43.877 / 1.602 | 0.105 / 1.362 | 4.688 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v1 | reference-5103 | completed | True / True | False | 44.105 / 1.562 | 0.107 / 1.263 | 4.670 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v1 | reference-5104 | completed | True / True | False | 43.278 / 1.702 | 0.112 / 1.978 | 4.668 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v1 | reference-5105 | completed | True / True | False | 35.824 / 1.842 | 0.811 / 11.582 | 4.634 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v1 | reference-5106 | completed | True / True | False | 43.150 / 1.369 | 0.105 / 0.542 | 4.668 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v1 | reference-5107 | completed | True / True | False | 39.243 / 1.942 | 0.710 / 9.434 | 4.672 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v1 | reference-5108 | completed | True / True | False | 42.767 / 1.764 | 0.174 / 4.608 | 4.650 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v1 | reference-5109 | completed | True / True | False | 43.902 / 1.578 | 0.109 / 1.333 | 4.672 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v1 | reference-5110 | completed | True / True | False | 43.979 / 1.576 | 0.110 / 1.329 | 4.682 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v1 | reference-5111 | completed | True / True | False | 44.476 / 1.934 | 0.122 / 1.758 | 4.678 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v1 | reference-5112 | faulted | False / False | True | 42.162 / 3.001 | n/a / n/a | 2.310 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v1 | gantry-reference | completed | True / True | False | 5.006 / 0.572 | 3.757 / 0.000 | 3.504 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v2 | failure-5101 | completed | False / False | False | 20.871 / 2.013 | 51.270 / 13.370 | 8.708 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v2 | failure-5104 | completed | False / False | False | 20.294 / 1.982 | 51.625 / 14.252 | 8.746 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v2 | failure-5105 | completed | False / False | False | 5.626 / 1.525 | 52.445 / 19.580 | 7.780 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v2 | failure-5107 | completed | False / False | False | 10.676 / 1.962 | 53.020 / 24.434 | 8.444 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v2 | failure-5108 | completed | True / True | False | 13.637 / 1.963 | 0.887 / 2.564 | 7.706 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v2 | failure-5109 | completed | False / False | True | 9.613 / 1.966 | 38.071 / 13.407 | 6.534 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v2 | failure-5110 | completed | False / False | False | 21.556 / 1.999 | 51.710 / 14.691 | 8.778 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v2 | failure-5111 | timed_out | False / False | False | 24.383 / 2.870 | n/a / n/a | 14.070 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v2 | reference-5101 | completed | True / True | False | 9.083 / 1.175 | 0.219 / 1.382 | 7.582 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v2 | reference-5102 | completed | True / True | False | 9.763 / 1.288 | 0.186 / 0.686 | 7.620 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v2 | reference-5103 | completed | True / True | False | 9.306 / 1.193 | 0.154 / 0.690 | 7.602 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v2 | reference-5104 | completed | True / True | False | 9.346 / 1.251 | 0.232 / 1.769 | 7.592 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v2 | reference-5105 | completed | True / False | True | 10.722 / 1.292 | 50.543 / 23.705 | 6.792 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v2 | reference-5106 | completed | True / True | False | 12.407 / 1.167 | 0.176 / 0.323 | 7.778 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v2 | reference-5107 | completed | True / False | True | 15.091 / 1.733 | 49.721 / 17.536 | 7.482 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v2 | reference-5108 | completed | True / True | False | 13.170 / 1.479 | 0.423 / 2.960 | 7.584 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v2 | reference-5109 | completed | True / True | False | 9.314 / 1.197 | 0.156 / 0.792 | 7.604 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v2 | reference-5110 | completed | True / True | False | 9.368 / 1.205 | 0.157 / 0.783 | 7.614 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v2 | reference-5111 | completed | True / True | False | 11.139 / 1.080 | 0.200 / 1.847 | 7.416 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v2 | reference-5112 | completed | False / False | False | 0.367 / 0.247 | 50.271 / 7.788 | 6.938 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v2 | gantry-reference | completed | True / True | False | 0.260 / 0.060 | 8.090 / 0.000 | 3.518 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v3 | failure-5101 | completed | False / False | False | 20.871 / 2.013 | 51.700 / 15.477 | 8.916 | True | {'hold': 5, 'tighten': 8, 'unload': 0, 'freeze': 926} |
| wasm-v3 | failure-5104 | completed | False / False | False | 20.294 / 1.982 | 51.946 / 16.142 | 8.926 | True | {'hold': 7, 'tighten': 7, 'unload': 0, 'freeze': 929} |
| wasm-v3 | failure-5105 | completed | False / False | False | 7.668 / 1.957 | 52.946 / 26.503 | 8.156 | True | {'hold': 6, 'tighten': 5, 'unload': 0, 'freeze': 920} |
| wasm-v3 | failure-5107 | completed | False / False | False | 10.676 / 1.962 | 53.151 / 25.164 | 8.476 | True | {'hold': 7, 'tighten': 6, 'unload': 0, 'freeze': 931} |
| wasm-v3 | failure-5108 | completed | True / True | False | 14.206 / 1.963 | 0.801 / 3.271 | 7.790 | False | {'hold': 941, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v3 | failure-5109 | completed | False / False | False | 9.613 / 1.966 | 51.361 / 13.351 | 7.934 | True | {'hold': 4, 'tighten': 8, 'unload': 0, 'freeze': 934} |
| wasm-v3 | failure-5110 | completed | False / False | False | 21.556 / 1.999 | 51.876 / 16.149 | 8.940 | True | {'hold': 7, 'tighten': 7, 'unload': 0, 'freeze': 934} |
| wasm-v3 | failure-5111 | timed_out | False / False | False | 24.383 / 2.870 | n/a / n/a | 14.070 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v3 | reference-5101 | completed | True / True | False | 9.083 / 1.175 | 0.207 / 1.278 | 7.610 | False | {'hold': 967, 'tighten': 1, 'unload': 0, 'freeze': 0} |
| wasm-v3 | reference-5102 | completed | True / True | False | 9.763 / 1.288 | 0.191 / 0.896 | 7.650 | False | {'hold': 984, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v3 | reference-5103 | completed | True / True | False | 9.306 / 1.193 | 0.153 / 0.890 | 7.632 | False | {'hold': 975, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v3 | reference-5104 | completed | True / True | False | 9.346 / 1.251 | 0.141 / 1.765 | 7.620 | False | {'hold': 974, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v3 | reference-5105 | completed | True / True | False | 10.722 / 1.292 | 0.179 / 2.176 | 12.474 | False | {'hold': 952, 'tighten': 4, 'unload': 0, 'freeze': 0} |
| wasm-v3 | reference-5106 | completed | True / True | False | 12.407 / 1.167 | 0.170 / 0.383 | 7.808 | False | {'hold': 974, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v3 | reference-5107 | completed | True / True | False | 15.307 / 1.733 | 0.830 / 6.228 | 7.642 | False | {'hold': 944, 'tighten': 32, 'unload': 0, 'freeze': 0} |
| wasm-v3 | reference-5108 | completed | True / True | False | 13.170 / 1.479 | 0.251 / 4.130 | 7.616 | False | {'hold': 957, 'tighten': 7, 'unload': 0, 'freeze': 0} |
| wasm-v3 | reference-5109 | completed | True / True | False | 9.314 / 1.197 | 0.153 / 0.991 | 7.638 | False | {'hold': 976, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v3 | reference-5110 | completed | True / True | False | 9.368 / 1.205 | 0.154 / 0.983 | 7.648 | False | {'hold': 981, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v3 | reference-5111 | completed | True / True | False | 11.139 / 1.080 | 0.187 / 2.109 | 7.440 | False | {'hold': 978, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v3 | reference-5112 | faulted | False / False | True | 5.597 / 1.153 | n/a / n/a | 14.000 | False | {'hold': 0, 'tighten': 0, 'unload': 0, 'freeze': 0} |
| wasm-v3 | gantry-reference | completed | True / True | False | 2.025 / 0.317 | 4.314 / 0.000 | 3.614 | False | {'hold': 489, 'tighten': 746, 'unload': 0, 'freeze': 0} |

## Measured charts and recorded-state GIFs

GIFs render recorded native MuJoCo poses without simulation stepping or interpolation. Ended clips hold the last recorded valid pose. They compare equal frame indices, not synchronized simulation time; numerical durations are above.

![outcomes](media/outcomes.png)

![native-measurements](media/native-measurements.png)

![wasm-measurements](media/wasm-measurements.png)

![failure-5101](media/failure-5101-comparison.gif)

![failure-5108](media/failure-5108-comparison.gif)

![reference-5105](media/reference-5105-comparison.gif)

![gantry-reference](media/gantry-reference-comparison.gif)

## Reproduction

Restore the existing `evidence/embodied-p5.3` input blobs with `scripts/reproduce-contact-fixtures.py`; run `prepare-persistent-validation.py`, both tuning manifests, `select-persistent-policy.py`, then `validate-contact-closure.py` / `.mjs` with v1/v2/v3 manifests. Use fresh output directories; outputs are never overwritten. `prepare-persistent-probes.py` creates the four additional probes.

Keep PR #65 draft pending review. No autonomous success improvement is claimed from closure completion alone.

## Build verification and provenance

Workspace tests/clippy, native build/tests/clippy, WASM build, browser physical regressions, integration-state isolation and package checks passed. All seven dedicated persistent-grasp tests passed, including a nonzero translation baseline under common rigid rotation and the +179°/−179° rotation-wrap case. Goose tests/clippy passed. Python discovered 80 tests: 71 passed and 9 installed-authoring/workspace dependency tests were skipped locally; CI covers those environments. The Goose live-runtime test is also explicitly ignored without its fixture environment; the dedicated tool projection regression ran. Logs include the initial invalid test fixture, shell/toolchain setup failures and subsequent successful checks.

The normalized runtime sources match the build tree; binary/WASM hashes and protocol/selection timestamps are in `provenance.json`. All 29 original restored fixture variants and 21 sessions were rechecked against the V2 content-addressed input index. V3 only adds policy and updates pins; unchanged meshes/models are referenced through the existing V2 evidence rather than duplicated. `raw/` retains both tuning policies, all 126 benchmark executions and both-host probes; compressed JSON retains every recorded diagnostic sample. `passed` means the experiment assertions passed, not that the grasp succeeded.
