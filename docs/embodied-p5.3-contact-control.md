# P5.3 — Contact-aware closure

Tracks #64. Existing fixed-target actions remain unchanged. The optional
`completion.contact_control` policy must match the configuration-pinned
`contact_control[action_id]` record. It is only valid for a bilateral grip
action. Opening targets must cover exactly the controlled axes and lie within
machine bounds.

The common Rust scheduler samples measured forces and global penetration,
advances bounded position-servo targets, holds for sustained bilateral contact,
and unloads on excessive force, ambiguous contacts, unexpected jaw contacts,
missing telemetry or a penetration warning. Hard physics guards are unchanged.
A sampled force threshold is not a guarantee of instantaneous force limitation;
actuator and contact dynamics may overshoot between observations. Completion
does not certify retention or lift. The policy operates during the closure action,
not as a persistent force controller during later motion.

## Unsuccessful closure and residual commands

A regulated timeout starts a release phase at the declared unload rate. It
returns `timed_out` only after the opening controls have actually been sent
through a validated physics step. At timeout the scheduler divides the
remaining commanded travel of each axis by its unload increment per step.
The slowest axis sets the ceiling in steps, plus one step for rounding. The
budget is capped at 30 additional simulated seconds and 100,000 steps. It
never extends during release. The receipt reports `release_step_limit` and
`release_accepted_steps`. Missing the deadline is terminal and requires a new
runtime. No contact that appears during this phase
can turn the timed-out attempt into a successful closure. Opening commands are
not a certificate that the jaws physically reached the open pose.

Terminal physical faults and cancellation never run a recovery step from an
invalid/cancelled state. The simulator retains its last actuator values but all
further stepping, idle waits and dispatch are blocked. A hardware adapter must
provide its own emergency-stop/de-energization behavior; freezing the simulated
scheduler does not establish hardware safety. Successful closure retains the
held position-servo command during subsequent motion, where force can change.

`closure_measurements` reports every-step sampled peaks for both legacy and
regulated bilateral actions, including a rejected terminal physics sample
marked diagnostic-only. Object/nonjaw force aggregates all contacts between
eligible payload bodies and nonjaw bodies; it is a support-force proxy, not
specifically an identified table measurement. No body identities are exposed.
The experiment also retains scoped per-pair forces in recorded observations.

Use scripts/prepare-regulated-closure.py to make separate experiment copies of
existing fixtures with explicitly selected policy values. Do not replace frozen
fixtures or relax geometry, timestep, solver settings, physical limits or
actuator force limits. Record policy selection before evaluation. Preserve
failed attempts and timeouts. Old task files are not automatically repinned.

## Acceptance evidence

- Compile, format, lint and run core/native/WASM/Goose regressions.
- Verify all eight historical closure faults under legacy behavior and compare
  the same recorded prefixes under regulated closure, on both hosts.
- Check successful reference grasps and the distinct XYZ gantry; include
  actual lift/retention where possible, not just a closure receipt.
- Measure sampled peak jaw and support forces, penetration, actuator controls,
  contact dwell, duration, timeouts, and terminal faults. Report every case.
- Verify no hard guard weakening, false completion, scope leak or runtime fork.
- Confirm P5.2 previews use exactly the same regulated scheduler and compare
  matched proposals against live execution.
- No provider calls are required. No claim of improved autonomous success until
  the later frozen P5 rerun.

## Reproduce the recorded comparison

### V3 persistent holding

An optional `contact_control.hold` policy extends regulation past closure:
`minimum_hold_force_n`, `reference_body`, `slip_warning_mm`, `slip_loss_mm`,
`slip_warning_deg`, `slip_loss_deg`, and `loss_dwell_s`. It is configuration-pinned.
The reference must belong to a declared jaw group. The minimum hold force must
lie between the contact-detection minimum and the maximum force threshold.

The canonical scheduler regulates during arm movement and idle waiting.
Relative translation is measured in the reference body's frame; relative
rotation uses `R_reference^T R_object` and the shortest SO(3) angle from the
closure baseline. Missing/nonfinite/malformed pose or contact telemetry is
unknown, never evidence of zero slip. Reflection matrices are rejected.

`grasp_hold` in native/WASM live observations and Goose's `get_contacts` reports
controller status, force and slip measurements, cumulative hold peaks, actual
control-response counts, and latched loss. `grasped_object` is still unset and
`stable_grasp_verified` stays false: monitored holding is not proof of task
success. The optional browser diagnostic observer receives detached raw step
samples, including rejected samples; those are diagnostic, not authoritative
observations.

Low force or slip warnings request rate-bounded tightening; overload or
unknown telemetry requests unloading. Missing contact/telemetry longer than
the policy dwell, excessive translation/rotation, or another contacted object
latches grasp loss. A latched loss cannot resume tightening just because
contact returns. Explicit commands addressing a held gripper axis clear the
old hold; successful regrasp establishes a new measured baseline. Terminal
physical faults stop stepping, including regulation, and suppress live hold
reports.

V3 validation uses `prepare-persistent-validation.py` on restored V2 inputs,
retains both native tuning attempts, selects with
`select-persistent-policy.py`, then runs the V1/V2/V3 manifests on both hosts.
`prepare-persistent-probes.py` creates separate release/regrasp, matched-preview
and empty-space probes. `report-persistent-validation.py` aggregates measured
results and renders recorded poses. These scripts do not invoke a provider.

The evidence includes content-addressed compressed inputs (including original
mesh licenses), byte-exact source fixtures, policy-derived fixtures, and recorded
sessions. Restore them to a **new** directory:

```sh
python scripts/reproduce-contact-fixtures.py evidence/embodied-p5.3 /new/p53-inputs
python scripts/validate-contact-closure.py target/debug/forma-service \
  /new/p53-inputs/legacy-cases.json /new/native-legacy
python scripts/validate-contact-closure.py target/debug/forma-service \
  /new/p53-inputs/selected-cases.json /new/native-selected
node scripts/validate-contact-closure.mjs \
  /new/p53-inputs/selected-cases.json /new/wasm-selected
```

Use `matched-cases.json` for exact P5.2 proposal execution and
`negative-cases.json` for empty-space timeout/release. `policy-a-tuning.json` and
`policy-b-tuning.json` retain the tuning subset. Policy selection is recorded in
the report; do not treat those three configurations as held-out validation.
Runtime/build instructions and native library environment variables are the
same as P5.2. None of these clients calls an LLM.
