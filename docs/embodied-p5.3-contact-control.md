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
