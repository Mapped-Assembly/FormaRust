# P5.3 — Contact-aware closure validation

Tested source: `781ed81bc8160de65ab5037fd8b11dac9a142510`. No LLM inference or paid APIs.

## Finding

Contact-aware closure reduces the original closure guard failures, but does **not** establish reliable grasp success. The selected policy has lift/retention regressions and force-threshold overshoot. Keep it experimental and keep this PR draft.

| Host | Original failures: regulated closure outcomes | Original failures: retained lifts | References: regulated lifts / retained |
|---|---|---:|---|
| native | {'completed': 8} | 2/8 | 11/12 / 10/12 |
| wasm | {'completed': 7, 'timed_out': 1} | 1/8 | 11/12 / 9/12 |

native same-host retention regressions: **reference-5105, reference-5112**.

wasm same-host retention regressions: **reference-5105, reference-5107**.

## Experimental policy and holdout

Two policies were declared before evaluation: A = 5 N, approach 0.2, unload 1.0, penetration warning 0.50; B = 15 N, approach 0.4, unload 1.0, warning 0.65. Rates are fractions of package-declared actuator rates. Opening coordinates come from the existing authorized opening action.

Tuning only: failure-5101, failure-5107, reference-5102. A had two terminal release-deadline faults and one completed/retained reference. B completed all three closures, but neither original failed configuration lifted successfully. The predeclared rule selected B for fewer terminal faults and more closures. All remaining 18 configurations were held out. All tuning outcomes are retained; reruns of tuning cases are not held-out evidence.

## Outcomes — closure, lift and retention are separate

Lift experiment: command the current TCP 50 mm upward in scene Y, require payload rise >=30 mm, then idle for 1 s and require >=30 mm retained rise with <=10 mm change. This is an external measurement protocol, not runtime robot logic or the full P5 autonomous task.

| Host / mode / subset | N | Closure statuses | Successful lifts | Retained | Lift action statuses | Retention action statuses |
|---|---:|---|---:|---:|---|---|
| native-legacy / all | 21 | {'faulted': 8, 'completed': 13} | 13 | 13 | {'not_attempted': 8, 'completed': 13} | {'not_attempted': 8, 'completed': 13} |
| native-legacy / original_failures | 8 | {'faulted': 8} | 0 | 0 | {'not_attempted': 8} | {'not_attempted': 8} |
| native-legacy / references | 12 | {'completed': 12} | 12 | 12 | {'completed': 12} | {'completed': 12} |
| native-legacy / gantry | 1 | {'completed': 1} | 1 | 1 | {'completed': 1} | {'completed': 1} |
| native-legacy / held_out | 18 | {'faulted': 6, 'completed': 12} | 12 | 12 | {'not_attempted': 6, 'completed': 12} | {'not_attempted': 6, 'completed': 12} |
| native-selected / all | 21 | {'completed': 21} | 14 | 13 | {'completed': 21} | {'completed': 20, 'faulted': 1} |
| native-selected / original_failures | 8 | {'completed': 8} | 2 | 2 | {'completed': 8} | {'completed': 8} |
| native-selected / references | 12 | {'completed': 12} | 11 | 10 | {'completed': 12} | {'completed': 11, 'faulted': 1} |
| native-selected / gantry | 1 | {'completed': 1} | 1 | 1 | {'completed': 1} | {'completed': 1} |
| native-selected / held_out | 18 | {'completed': 18} | 13 | 12 | {'completed': 18} | {'completed': 17, 'faulted': 1} |
| native-matched / all | 21 | {'completed': 21} | 14 | 13 | {'completed': 21} | {'completed': 20, 'faulted': 1} |
| wasm-legacy / all | 21 | {'faulted': 9, 'completed': 12} | 12 | 12 | {'not_attempted': 9, 'completed': 12} | {'not_attempted': 9, 'completed': 12} |
| wasm-legacy / original_failures | 8 | {'faulted': 8} | 0 | 0 | {'not_attempted': 8} | {'not_attempted': 8} |
| wasm-legacy / references | 12 | {'completed': 11, 'faulted': 1} | 11 | 11 | {'completed': 11, 'not_attempted': 1} | {'completed': 11, 'not_attempted': 1} |
| wasm-legacy / gantry | 1 | {'completed': 1} | 1 | 1 | {'completed': 1} | {'completed': 1} |
| wasm-legacy / held_out | 18 | {'faulted': 7, 'completed': 11} | 11 | 11 | {'not_attempted': 7, 'completed': 11} | {'not_attempted': 7, 'completed': 11} |
| wasm-selected / all | 21 | {'completed': 20, 'timed_out': 1} | 13 | 11 | {'completed': 19, 'faulted': 1, 'not_attempted': 1} | {'completed': 17, 'not_attempted': 2, 'faulted': 2} |
| wasm-selected / original_failures | 8 | {'completed': 7, 'timed_out': 1} | 1 | 1 | {'completed': 6, 'faulted': 1, 'not_attempted': 1} | {'completed': 6, 'not_attempted': 2} |
| wasm-selected / references | 12 | {'completed': 12} | 11 | 9 | {'completed': 12} | {'completed': 10, 'faulted': 2} |
| wasm-selected / gantry | 1 | {'completed': 1} | 1 | 1 | {'completed': 1} | {'completed': 1} |
| wasm-selected / held_out | 18 | {'completed': 17, 'timed_out': 1} | 12 | 10 | {'completed': 16, 'faulted': 1, 'not_attempted': 1} | {'completed': 14, 'not_attempted': 2, 'faulted': 2} |
| wasm-matched / all | 21 | {'completed': 21} | 13 | 11 | {'completed': 20, 'faulted': 1} | {'completed': 18, 'not_attempted': 1, 'faulted': 2} |

## Every configuration

Every-step peak values below include diagnostic-only rejected terminal samples. Nonjaw force is the peak per eligible payload against all nonjaw bodies, not just a named table. Separate native static-support pair measurements at 20 ms cadence and actual sustained dwell values are in `measurement-summary.json`. A fault receipt's timestamp is last-valid time; its rejected diagnostic sample is one timestep later.

| Host / mode | Case | Split | Closure | Peak jaw N | Peak nonjaw N | Peak depth mm | Duration s | Contact dwell s | Lift / retention |
|---|---|---|---|---:|---:|---:|---:|---:|---|
| native-legacy | failure-5101 | tuning | faulted | 14.7006 | 14.1914 | 3.029928 | 2.236 | 0.000 | False / False |
| native-legacy | failure-5104 | held_out | faulted | 14.7566 | 14.6158 | 3.012350 | 2.248 | 0.000 | False / False |
| native-legacy | failure-5105 | held_out | faulted | 9.4411 | 11.6373 | 3.015945 | 2.466 | 0.000 | False / False |
| native-legacy | failure-5107 | tuning | faulted | 14.6585 | 16.0716 | 3.035882 | 2.238 | 0.000 | False / False |
| native-legacy | failure-5108 | held_out | faulted | 24.0970 | 16.9194 | 3.022023 | 2.236 | 0.000 | False / False |
| native-legacy | failure-5109 | held_out | faulted | 13.6579 | 14.4072 | 3.000729 | 2.236 | 0.000 | False / False |
| native-legacy | failure-5110 | held_out | faulted | 14.8845 | 14.6105 | 3.015490 | 2.242 | 0.000 | False / False |
| native-legacy | failure-5111 | held_out | faulted | 47.3806 | 24.5322 | 3.023587 | 2.716 | 0.000 | False / False |
| native-legacy | reference-5101 | held_out | completed | 42.6316 | 5.6699 | 2.021820 | 2.720 | 0.200 | True / True |
| native-legacy | reference-5102 | tuning | completed | 42.2815 | 6.2020 | 2.023931 | 2.720 | 0.200 | True / True |
| native-legacy | reference-5103 | held_out | completed | 42.0667 | 5.8036 | 1.992811 | 2.720 | 0.200 | True / True |
| native-legacy | reference-5104 | held_out | completed | 41.9324 | 5.8650 | 2.118132 | 2.720 | 0.200 | True / True |
| native-legacy | reference-5105 | held_out | completed | 36.4504 | 5.5437 | 2.196715 | 2.720 | 0.200 | True / True |
| native-legacy | reference-5106 | held_out | completed | 42.5861 | 7.8746 | 1.713297 | 2.720 | 0.200 | True / True |
| native-legacy | reference-5107 | held_out | completed | 39.2612 | 10.5771 | 2.187869 | 2.720 | 0.200 | True / True |
| native-legacy | reference-5108 | held_out | completed | 42.8201 | 7.0409 | 2.024152 | 2.720 | 0.200 | True / True |
| native-legacy | reference-5109 | held_out | completed | 42.0528 | 5.8313 | 2.021126 | 2.720 | 0.200 | True / True |
| native-legacy | reference-5110 | held_out | completed | 42.0481 | 5.8769 | 2.019335 | 2.720 | 0.200 | True / True |
| native-legacy | reference-5111 | held_out | completed | 43.5381 | 13.4277 | 1.745331 | 2.720 | 0.200 | True / True |
| native-legacy | reference-5112 | held_out | completed | 40.4808 | 6.3327 | 2.997623 | 2.720 | 0.200 | True / True |
| native-legacy | gantry-reference | held_out | completed | 5.0000 | 0.2453 | 0.569952 | 1.034 | 0.200 | True / True |
| native-selected | failure-5101 | tuning | completed | 12.6269 | 9.7188 | 2.002340 | 6.898 | 0.200 | False / False |
| native-selected | failure-5104 | held_out | completed | 13.1735 | 10.1906 | 1.978151 | 6.984 | 0.200 | False / False |
| native-selected | failure-5105 | held_out | completed | 7.0910 | 8.0353 | 1.868233 | 5.810 | 0.200 | False / False |
| native-selected | failure-5107 | tuning | completed | 11.6594 | 10.8468 | 1.970888 | 6.768 | 0.200 | False / False |
| native-selected | failure-5108 | held_out | completed | 15.2854 | 10.7019 | 1.974118 | 5.828 | 0.200 | True / True |
| native-selected | failure-5109 | held_out | completed | 8.7663 | 9.0372 | 1.964034 | 6.146 | 0.200 | False / False |
| native-selected | failure-5110 | held_out | completed | 13.4472 | 10.0817 | 1.993267 | 6.948 | 0.200 | False / False |
| native-selected | failure-5111 | held_out | completed | 19.4481 | 11.7118 | 1.970982 | 5.536 | 0.200 | True / True |
| native-selected | reference-5101 | held_out | completed | 5.7741 | 3.8210 | 0.811643 | 5.656 | 0.200 | True / True |
| native-selected | reference-5102 | tuning | completed | 6.6457 | 4.3719 | 0.890447 | 5.662 | 0.200 | True / True |
| native-selected | reference-5103 | held_out | completed | 6.4898 | 4.2519 | 0.857625 | 5.658 | 0.200 | True / True |
| native-selected | reference-5104 | held_out | completed | 6.3602 | 4.1792 | 0.846352 | 5.640 | 0.200 | True / True |
| native-selected | reference-5105 | held_out | completed | 8.5659 | 5.7717 | 1.054782 | 5.726 | 0.200 | True / False |
| native-selected | reference-5106 | held_out | completed | 9.1145 | 5.9814 | 0.864889 | 5.824 | 0.200 | True / True |
| native-selected | reference-5107 | held_out | completed | 11.9511 | 7.9768 | 1.409911 | 5.656 | 0.200 | True / True |
| native-selected | reference-5108 | held_out | completed | 8.0769 | 5.4039 | 0.906069 | 5.644 | 0.200 | True / True |
| native-selected | reference-5109 | held_out | completed | 6.4786 | 4.2455 | 0.854898 | 5.656 | 0.200 | True / True |
| native-selected | reference-5110 | held_out | completed | 6.5188 | 4.2719 | 0.858982 | 5.656 | 0.200 | True / True |
| native-selected | reference-5111 | held_out | completed | 13.7658 | 8.7725 | 0.976821 | 5.488 | 0.200 | True / True |
| native-selected | reference-5112 | held_out | completed | 0.3671 | 0.4355 | 0.246843 | 5.020 | 0.200 | False / False |
| native-selected | gantry-reference | held_out | completed | 0.2581 | 0.2453 | 0.064013 | 1.048 | 0.200 | True / True |
| wasm-legacy | failure-5101 | tuning | faulted | 14.2454 | 13.8653 | 3.038733 | 2.252 | 0.000 | False / False |
| wasm-legacy | failure-5104 | held_out | faulted | 15.1238 | 14.3863 | 3.036705 | 2.254 | 0.000 | False / False |
| wasm-legacy | failure-5105 | held_out | faulted | 9.9516 | 12.1128 | 3.012558 | 2.424 | 0.000 | False / False |
| wasm-legacy | failure-5107 | tuning | faulted | 17.1789 | 16.3209 | 3.012720 | 2.228 | 0.000 | False / False |
| wasm-legacy | failure-5108 | held_out | faulted | 24.6989 | 17.4606 | 3.019021 | 2.244 | 0.000 | False / False |
| wasm-legacy | failure-5109 | held_out | faulted | 16.6319 | 14.0638 | 3.011320 | 2.242 | 0.000 | False / False |
| wasm-legacy | failure-5110 | held_out | faulted | 14.6656 | 14.0419 | 3.009682 | 2.250 | 0.000 | False / False |
| wasm-legacy | failure-5111 | held_out | faulted | 24.3826 | 15.5160 | 3.005010 | 1.974 | 0.000 | False / False |
| wasm-legacy | reference-5101 | held_out | completed | 43.6222 | 8.8476 | 1.648693 | 2.720 | 0.200 | True / True |
| wasm-legacy | reference-5102 | tuning | completed | 43.8772 | 9.3789 | 1.601588 | 2.720 | 0.200 | True / True |
| wasm-legacy | reference-5103 | held_out | completed | 44.1051 | 8.8057 | 1.561714 | 2.720 | 0.200 | True / True |
| wasm-legacy | reference-5104 | held_out | completed | 43.2779 | 9.1473 | 1.701593 | 2.720 | 0.200 | True / True |
| wasm-legacy | reference-5105 | held_out | completed | 35.8242 | 8.5902 | 1.842011 | 2.720 | 0.200 | True / True |
| wasm-legacy | reference-5106 | held_out | completed | 43.1496 | 10.5007 | 1.368944 | 2.720 | 0.200 | True / True |
| wasm-legacy | reference-5107 | held_out | completed | 39.2430 | 11.2914 | 1.941793 | 2.720 | 0.200 | True / True |
| wasm-legacy | reference-5108 | held_out | completed | 42.7669 | 10.6215 | 1.764072 | 2.720 | 0.200 | True / True |
| wasm-legacy | reference-5109 | held_out | completed | 43.9017 | 8.8637 | 1.578033 | 2.720 | 0.200 | True / True |
| wasm-legacy | reference-5110 | held_out | completed | 43.9793 | 8.9121 | 1.576270 | 2.720 | 0.200 | True / True |
| wasm-legacy | reference-5111 | held_out | completed | 44.4758 | 14.1359 | 1.933816 | 2.720 | 0.200 | True / True |
| wasm-legacy | reference-5112 | held_out | faulted | 42.1622 | 6.0073 | 3.000727 | 2.310 | 0.000 | False / False |
| wasm-legacy | gantry-reference | held_out | completed | 5.0064 | 0.2453 | 0.571558 | 1.034 | 0.200 | True / True |
| wasm-selected | failure-5101 | tuning | completed | 20.8713 | 9.6201 | 2.012688 | 6.830 | 0.200 | False / False |
| wasm-selected | failure-5104 | held_out | completed | 20.2938 | 10.3105 | 1.981814 | 6.860 | 0.200 | False / False |
| wasm-selected | failure-5105 | held_out | completed | 5.6255 | 6.4546 | 1.525167 | 5.920 | 0.200 | False / False |
| wasm-selected | failure-5107 | tuning | completed | 10.6764 | 10.4359 | 1.962308 | 6.556 | 0.200 | False / False |
| wasm-selected | failure-5108 | held_out | completed | 13.6373 | 11.1208 | 1.962689 | 5.824 | 0.200 | True / True |
| wasm-selected | failure-5109 | held_out | completed | 9.6125 | 8.8725 | 1.965544 | 5.990 | 0.200 | False / False |
| wasm-selected | failure-5110 | held_out | completed | 21.5560 | 10.2469 | 1.999350 | 6.882 | 0.200 | False / False |
| wasm-selected | failure-5111 | held_out | timed_out | 24.3826 | 15.5159 | 2.870426 | 13.870 | 0.000 | False / False |
| wasm-selected | reference-5101 | held_out | completed | 9.0832 | 5.9467 | 1.175039 | 5.646 | 0.200 | True / True |
| wasm-selected | reference-5102 | tuning | completed | 9.7633 | 6.3538 | 1.288212 | 5.652 | 0.200 | True / True |
| wasm-selected | reference-5103 | held_out | completed | 9.3063 | 6.0402 | 1.192827 | 5.652 | 0.200 | True / True |
| wasm-selected | reference-5104 | held_out | completed | 9.3456 | 6.0746 | 1.250632 | 5.644 | 0.200 | True / True |
| wasm-selected | reference-5105 | held_out | completed | 10.7218 | 7.0716 | 1.292384 | 5.720 | 0.200 | True / False |
| wasm-selected | reference-5106 | held_out | completed | 12.4073 | 8.0634 | 1.166564 | 5.830 | 0.200 | True / True |
| wasm-selected | reference-5107 | held_out | completed | 15.0908 | 9.6224 | 1.732954 | 5.642 | 0.200 | True / False |
| wasm-selected | reference-5108 | held_out | completed | 13.1701 | 8.6074 | 1.479260 | 5.656 | 0.200 | True / True |
| wasm-selected | reference-5109 | held_out | completed | 9.3139 | 6.0451 | 1.196983 | 5.652 | 0.200 | True / True |
| wasm-selected | reference-5110 | held_out | completed | 9.3676 | 6.0798 | 1.205378 | 5.652 | 0.200 | True / True |
| wasm-selected | reference-5111 | held_out | completed | 11.1395 | 7.3471 | 1.080425 | 5.460 | 0.200 | True / True |
| wasm-selected | reference-5112 | held_out | completed | 0.3666 | 0.4354 | 0.247145 | 5.020 | 0.200 | False / False |
| wasm-selected | gantry-reference | held_out | completed | 0.2597 | 0.2453 | 0.059600 | 1.048 | 0.200 | True / True |

## Canonical controller and matched P5.2 previews

Native and WASM share `Execution::tick`, `regulated_controls`, completion dwell and the original hard guards. P5.2 forks this same Execution and uses the same host physics-step function with complete integration state. All 21 exact opening/initially-solved-reaching/regulated-closing sequences were tested on each host. Preview queries were repeated identically and did not change live observations; WASM also checks the entire integration vector and scheduler snapshot. Exact matched terminal physical diagnostics ignore only the caller request ID. Budget-limited predictions remain unknown and are not counted as matched successes.

| Host | Matched case | Prediction | Actual closure |
|---|---|---|---|
| native | matched-failure-5101 | completed_candidate_closure | completed |
| native | matched-failure-5104 | completed_candidate_closure | completed |
| native | matched-failure-5105 | completed_candidate_closure | completed |
| native | matched-failure-5107 | completed_candidate_closure | completed |
| native | matched-failure-5108 | completed_candidate_closure | completed |
| native | matched-failure-5109 | completed_candidate_closure | completed |
| native | matched-failure-5110 | completed_candidate_closure | completed |
| native | matched-failure-5111 | completed_candidate_closure | completed |
| native | matched-reference-5101 | completed_candidate_closure | completed |
| native | matched-reference-5102 | completed_candidate_closure | completed |
| native | matched-reference-5103 | completed_candidate_closure | completed |
| native | matched-reference-5104 | completed_candidate_closure | completed |
| native | matched-reference-5105 | completed_candidate_closure | completed |
| native | matched-reference-5106 | completed_candidate_closure | completed |
| native | matched-reference-5107 | completed_candidate_closure | completed |
| native | matched-reference-5108 | completed_candidate_closure | completed |
| native | matched-reference-5109 | completed_candidate_closure | completed |
| native | matched-reference-5110 | completed_candidate_closure | completed |
| native | matched-reference-5111 | completed_candidate_closure | completed |
| native | matched-reference-5112 | completed_candidate_closure | completed |
| native | matched-gantry-reference | completed_candidate_closure | completed |
| wasm | matched-failure-5101 | completed_candidate_closure | completed |
| wasm | matched-failure-5104 | completed_candidate_closure | completed |
| wasm | matched-failure-5105 | completed_candidate_closure | completed |
| wasm | matched-failure-5107 | completed_candidate_closure | completed |
| wasm | matched-failure-5108 | completed_candidate_closure | completed |
| wasm | matched-failure-5109 | completed_candidate_closure | completed |
| wasm | matched-failure-5110 | completed_candidate_closure | completed |
| wasm | matched-failure-5111 | completed_candidate_closure | completed |
| wasm | matched-reference-5101 | completed_candidate_closure | completed |
| wasm | matched-reference-5102 | completed_candidate_closure | completed |
| wasm | matched-reference-5103 | completed_candidate_closure | completed |
| wasm | matched-reference-5104 | completed_candidate_closure | completed |
| wasm | matched-reference-5105 | completed_candidate_closure | completed |
| wasm | matched-reference-5106 | completed_candidate_closure | completed |
| wasm | matched-reference-5107 | completed_candidate_closure | completed |
| wasm | matched-reference-5108 | completed_candidate_closure | completed |
| wasm | matched-reference-5109 | completed_candidate_closure | completed |
| wasm | matched-reference-5110 | completed_candidate_closure | completed |
| wasm | matched-reference-5111 | completed_candidate_closure | completed |
| wasm | matched-reference-5112 | completed_candidate_closure | completed |
| wasm | matched-gantry-reference | completed_candidate_closure | completed |

## Residual commands and defects corrected

- Formatted the new implementation and fixed the test lint failure.
- Malformed/negative contact-pair telemetry is unknown rather than permission to tighten or complete.
- Original regulated timeouts left residual closing commands. Timeout now initiates rate-bounded unloading and returns recoverably only after opening commands have been applied through a validated step. A two-second release deadline is terminal; tuning policy A exposed this limitation and those faults remain in the evidence.
- Terminal faults/cancellation do not step or attempt recovery from invalid state. The stopped simulator retains the last controls. This is not a hardware de-energization guarantee.
- Legacy fixed-target closure behavior and original fault times are checked; diagnostic measurements add no actuation.
- Integer-valued policy coordinates (XYZ gantry) initially failed raw JSON equality after float serialization. Validation now compares deserialized policy values while retaining the exact configuration hash pin; the failed startup attempts remain in the evidence.
- P5.2 now distinguishes controller-only terminal failure from a rejected physical sample and includes the closure controller/measurement summary. Matched successful closures compare these summaries exactly, not merely status strings.

Real empty-space gantry negative regressions: both original and matched proposals timed out on both hosts after 12.832 s of closure/release. Both applied declared opening controls, remained valid for a subsequent 0.2 s idle wait, and reported zero jaw force; no closure, lift or retention success was claimed. These two cases per host are separate from the 21-case evaluation.

## Constraints and limitations

All twelve frozen fixture hashes were verified. Derived configurations differ only by policy, and machine/observation pins are repinned by `prepare-regulated-closure.py`; physical files are byte-identical. Physical limits, actuator force limits, masses, geometry, solver settings and timestep were unchanged. No robot/object-specific runtime coordinates or logic were introduced.

Native MuJoCo 3.3.7 and WASM 4.1.0 remain different engine versions. Outcomes and numerical differences are retained per host. Force thresholds are feedback thresholds, not hard force caps; peaks can overshoot. Regulation stops after closure completion. Subsequent transport can lose contact or trigger a physical guard. Successful closure alone must not be reported as a successful lift or autonomous improvement.

## Comparison charts and actual-state GIFs

Charts are calculated directly from measured JSON. GIFs render recorded joint/body poses through MuJoCo without stepping or interpolating new trajectories; ended clips hold their final valid frame and do not fabricate a fault state.

![Measured closure comparison](media/closure-comparison.png)

![Outcomes](media/outcomes.png)

### failure-5101
![failure-5101 actual closure comparison](media/failure-5101-comparison.gif)

### failure-5108
![failure-5108 actual closure comparison](media/failure-5108-comparison.gif)

### reference-5102
![reference-5102 actual closure comparison](media/reference-5102-comparison.gif)

### gantry-reference
![gantry-reference actual closure comparison](media/gantry-reference-comparison.gif)

## Additional interpretation checks

All eight legacy failures on **both** hosts report `penetration_limit` with the selected payload geometry against `table`; this reproduces the original mechanism, not just an arbitrary fault status. WASM reference-5112 already faults under legacy closure, consistent with the existing engine-version difference. WASM failure-5111 times out under immediate regulated closure but completes under the preview's additional opening/reaching sequence; the matched forecast does not predict the different immediate-closure experiment.

The 42 matched evaluation forecasts (21 per host) agree on closure status and exact per-step measurement/controller summaries. The additional matched empty-space cases also agree on timeout and applied opening controls. Actual post-closure physical faults remain: native reference-5105 during retention; WASM failure-5109 during lift, and references 5105/5107 during retention. These are terminal guard faults and are not reported as controller timeouts or successful retention.

Byte-exact inputs restore with `scripts/reproduce-contact-fixtures.py`; all 29 input fixture variants and 21 sessions were restored and hash-checked. A restored-input gantry smoke run repeated the final closure measurements and completed lift/retention. See `input-index.json`, `input-blobs/`, and the reproduction commands in `docs/embodied-p5.3-contact-control.md`.

## Verification and provenance

**87 workspace tests, 3 native engine/isolation tests, 8 Goose tests and 79 Python tests passed.** Workspace/native/Goose clippy passed; formatting, native and WASM builds, shared physical regressions, full-state-copy tests and npm package checks passed. The final native isolation test also exercises regulated previews. Fixture derivation tests reject invalid policies and verify unchanged physical/configuration fields.

All initial build/lint failures, gantry startup rejections, retention-fault client failures and tuning runs are retained under `raw/`. Physical faults are outcomes, not discarded test cases. `passed` in experiment JSON means experiment assertions passed, not that the grasp/lift succeeded. Source/build and artifact hashes are in `provenance.json` and `sha256.json`.
