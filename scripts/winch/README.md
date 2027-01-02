# Winch qualification v1 · #433 M0

This is an independent reduced-model benchmark, with synthetic SI parameters chosen for numerical discrimination. The steady case comes from #433. All additional values below are engineering test assumptions, with no hardware calibration. Change them only in a reviewed benchmark revision with a new reference and change rationale. Keep the oracle out of production, WASM and viewer bundles.

## Reproduce from repository root

Python 3.11, standard library only. The first command runs under existing Rust core CI discovery. The second prints reference samples to stdout.

```sh
python3 -m unittest discover -s scripts/ci -p test_winch433.py -v
python3 scripts/winch/reference.py
```

## M2 · Native power loop

Using the MuJoCo 4.1.0 link and loader environment from execution.yml, run

```sh
cargo test --locked -p forma-core --test winch433
cargo test --locked -p forma-service --features mujoco --test drive433
cargo build --locked -p forma-service --features mujoco
python3 scripts/winch/verify_drive.py target/debug/forma-service target/winch433
FORMA_WINCH_REPORT=target/winch433-10.json python3 scripts/winch/acceptance.py
```

The integration test launches the installed CLI at 100 and 50 µs. Optional report prefixes produce -10.json and -20.json. The M3 checks also emit -traces-10.json and -traces-20.json with the signed motion, controller observations, transition causes and energy accounts. No oracle is loaded by Rust.

Send the JSON returned by verify_drive.request to `forma-service electromechanical` on stdin. It uses the M1 fixture with the load lowered for the frozen 5 m stroke. The service returns the compiled graph, optional replacement graph, generated MJCF, accepted ticks and samples each millisecond. Movement is an optional connector translation in scene metres after a whole millisecond, before the next tick. Recompilation determines continuity. The model supports one series drive chain with independent sensor wiring. The cable remains taut. Slack, slip, regenerative battery charging and general circuit solving are outside this model.

Use one independent upward coordinate q in the taut limit. With n = G/r the motor speed is n times measured slide velocity, reflected armature is J n², and the MuJoCo motor maps shaft torque to force with gain n. Each trial begins with a copy of the last accepted MuJoCo data. Solve the winding equation at midpoint with temperature-dependent resistance, back EMF and nonnegative diode current. Apply net torque to the trial using RK4. Iterate on returned velocity and temperature until both changes are at most 1e−12 in SI, at most 12 trials. An open circuit retains winding energy and removes battery input. Diode extinction is clamped within one substep. Compare reflected shaft reaction to payload force balance and account for work, heat and losses before swapping buffers. Failure discards the trial without advancing the accepted clock or publishing a partial run.

The native MuJoCo host must advertise physics.electromechanical as measured physics. The report is a JSON map keyed by the experiment names below. Use the field names and millisecond keys printed by reference.py. Populate them from signed engine observations. Never feed oracle output into acceptance. The numerical comparison alone cannot authenticate provenance. Require a clean rerun from pinned inputs, raw traces, compiled graph, revisions, solver settings, accepted ticks and per-channel entity IDs for sign-off.

## M3 · Sensing, interruption and recovery

Use the same commands above. Both resolutions run against the unchanged reference and scorer. The native integration test launches [the M3 probes](protection.py) through the service binary. The following are measured synthetic results at 100 µs, not hardware ratings.

| Intervention | Observation |
| --- | --- |
| Blocked, 35 A winding limit, passive fuse | 32.015 A²s after 50 ms and 202.165 A²s after 300 ms |
| Same lock, 12 A winding limit | 2.129 A²s after 300 ms, 2.450 A supply current |
| Series fuse at 100 A²s, 35 A limit | Opens at 149.9 ms. Replacement alone leaves duty at zero. |
| Separate signal pins at 1 s | Feedback expires at 1.015 s. Reconnection alone leaves the latch set. |
| Regulated heating, 0.8 versus 3 W/K | Passive final rises of 33.983 K and 8.732 K. First hot crossing at 107.703 s only with weaker cooling. |

**Inputs.** Add `"settings":{"limit":35,"fuse":100}` and `"locked":true` to the cold characterization request. Omission defaults to 40 A and 500 A²s. Explicit null fuse means passive observation. The lock is a MuJoCo joint equality at the initial position. It does not set velocity, temperature, current or fault flags. Compare measured constraint force with the impulse inferred from torque and acceleration. Reaction work is signed in stop_work_j and deducted from exported losses. The averaged buck uses supply current equal to duty times winding current. Dose integrates squared midpoint supply current on accepted ticks, opening on the first threshold crossing. The short control removes power at release. Leaving it powered during acceleration can exhaust the remaining fuse budget even after the obstruction clears.

Use `"actions":[[300,"release"],[350,"replace"],[400,"rearm"]]` for operator inputs at millisecond boundaries. A replacement cannot clear the motion latch. A speed setting enables sampled PI. A speed action changes its target. A move action edits connector placement and recompiles the assembly. The controller receives only delayed quantized positions through the wired signal path. Its speed estimate is invalid until two consecutive samples arrive. Fixed duty is independent of feedback. Run two lift and controlled descent cycles on one thermal state and compare to a separate integration of the measured winding current.

**Thermal isolation.** The separate thermal_bench request takes cooling, active and segments of [regulated amperes, duration in ms]. It measures thermal hysteresis at 1 ms using a regulated source, independent of shaft dynamics. The same hysteresis controls the coupled drive current limit. The short live lift cycles validate thermal continuity, not a full-load overheat. Offline resume and cross-host trajectory replay remain M4.

## Frozen numerical cases

Positive is lifting. Initially at rest, zero current, ambient 20 °C, suspended with at least 0.1 m below and 5 m above. No hidden support. Gravity 9.81 m/s², radius 0.05 m, ratio 20 motor turns per drum turn, payload 20 kg, source 24 V with 0.20 Ω internal resistance. Constant flux Kt = 0.10 N m/A and Ke = 0.10 V s/rad. Cold winding 0.40 Ω, 12 mH. Ideal closed contacts and averaged full-duty drive unless specified.

1. **Steady.** Nominal, light/heavy (10/30 kg), weak (0.60 Ω source), fast/slow (10/30 ratio). Isothermal, lossless transmission. Use the inertia below. Score each of the 101 observations from 2.0 through 3.0 s at 10 ms spacing within 1% of static balance. Export the interval mean too for the summary scorer. Fail early termination, missing samples or unsettled motion. No protection active.
2. **Lift and unplug.** Inextensible, tension-only taut limit with zero slip and rigid backdrivable gear. Motor-side inertia excluding payload 0.002 kg m². Transmission drag 0.0004 N m s/rad at motor. Tension must stay positive and match m(g+a) within 1% or 0.1 N, whichever is larger. Winding R = 0.4(1+0.00393 ΔT), heat capacity 100 J/K, cooling 0.8 W/K. Only winding heat enters this mass. Charge source resistance, drag and ambient cooling to exported losses. Stored change includes inductance, rotation, translation, elevation and winding heat. Require 1.5 m by 4 s, measured positive shaft work and source draw. In the separate unplug run, physically open supply just after the 1000 ms sample. Ideal recirculation diode, no reverse current. Stop at 1200 ms before reversal. The small initial drop during current buildup is intentional.
3. **Protection bench.** Cold isothermal rotor held by a physical stop from rest. Ideal buck clamps winding current at 35 A (short 50 ms and sustained 300 ms) or 12 A (limited 300 ms). First measure prospective source I²t with a noninterrupting monitor. Then repeat with a series latching fuse at 100 A²s, no cooling over the test. The active fuse must interrupt at the first crossing within 1 ms of the independent root of locked(t, limit). Only sustained crosses. Verify contact reaction and zero speed, current decay after opening and no restart until replacement plus new command. Never require post-trip measured current to match the prospective trace.
4. **Thermal bench.** Independently regulate winding current at 10 A for 30 s then zero for 10 s, six cycles. Compare final rise at 0.8 and 3 W/K with exact piecewise exponential solutions. Use a passive monitor for characterization. In the active run halve the 10 A limit at 25 K rise, restore at 20 K. Require first crossing within 0.1 s of the analytic solution and no trip with stronger cooling. Repeat actual lift cycles with return under controlled lowering, retaining thermal state. Compare temperature to integration of measured winding heating and cooling within 0.1 K. Do not substitute bench currents for lift currents.

Reference integration is classical RK4 at 100 µs with a 50 µs refinement, splitting at the supply edge. Require ≤0.0001 absolute difference at oracle sample times. Production must repeat at half its declared step and remain within the same scoring envelope. Score each numeric channel within 1% of reference with absolute floors of 0.02 A, 0.002 K rise, 0.0002 m or m/s and 0.001 otherwise in SI. At every transient sample require |source work − stored change − exported loss| ≤ max(0.001 J, 1% of absolute source work). Reject a local electrical or mechanical port work discrepancy over the same bounds using absolute exchanged work. Reject incomplete, nonfinite or unconverged steps atomically.

## Integrated gates beyond the numerical summary

- For full-duty lift use 40 A winding limit and 500 A²s fuse (the blocked-rotor bench uses a separate 100 A²s element). At 4 s the nominal run must remain powered. For speed feedback use an independently powered 4096 count/rev motor encoder, 5 ms samples, one-sample latency, backward difference and a 15 ms stale deadline. Initial zero integral, 0.35 m/s setpoint, duty clipped to [0,1], PI gains 1 s/m and 5/m, freeze integration when driving further into saturation. Require ≤5% steady tracking error over 2–3 s with nominal load. Unplug signal immediately after 1 s. Disable duty on expiry within one controller period, latch until valid feedback and rearm. Repeat fixed duty and require unchanged power trace. No world truth or fault flags to the controller.
- Test physical open return, mismatched polarity, stale pins, conflicting shaft drivers, incompatible units, harness reach and swept clearance. Require exact entity and field on invalid bindings. A valid open circuit runs with zero source current. Inspect aligned CAD, harness, schematic and BOM by shared IDs.
- Save during lift, freewheel and just before fuse opening. Resume native ↔ offline WASM with identical event order and accepted ticks, using the numeric bounds above. Vary recording and rendering. Require unseen parameter and intervention sweeps, no-op controls, renamed IDs and a data-only flywheel. Reject reversed torque, deleted back EMF, fuse bypass, stale feedback and hidden lift assistance. Only external interventions may be scheduled.

## Dependency map

Existing dev provides host discovery, MuJoCo bindings and EcoIR-specific studies. M1 needs #236 typed ports, units, conservation and scene bindings through #359 M1. M2 needs #237 stepping, #239 convergence, #359 M2/M4 shared circuit and thermal components and bidirectional torque exchange. M3 adds protection and sensor state. M4 shares #359 M3 observations and #106/#108 resume and portability. M5 applies #359 M5 reuse. No duplicate study compiler or dependency on completion of the Hahn fixture. Physical validation remains separate under #246.
