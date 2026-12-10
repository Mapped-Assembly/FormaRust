# P5.2: advisory grasp feasibility

`check_grasp_feasibility` accepts an observed epoch/revision, scoped object ID,
proposed TCP pose, and authorized opening/closing actions and parameters.
It is a read-only query; it never authorizes bypassing a guard.

## Two distinct forecasts

1. **Geometry:** bounded frozen-world closure sampling, using compiled contact
   geometry and shared Rust classification. Reports interference, no bilateral
   contact, a bilateral geometry candidate, incomplete telemetry, or unresolved
   local IK. Frozen objects cannot move out of a closing jaw's way. Consequently
   this screening can reject configurations that succeed dynamically. A
   geometric candidate is not a stable-grasp certificate.
2. **Optional dynamics:** copy the current integration state and fork the
   canonical `Execution` scheduler. Dispatch the requested opening, the
   initially IK-resolved arm targets, and the requested closure through ordinary
   package authorization, completion contracts and physics guards. Report a
   predicted physical fault, completed candidate closure, target not established,
   incomplete action, or unknown budget/unavailable outcome. No lift/retention
   test or trajectory planner is implied.

Opening and reaching are part of the dynamic proposal even when the live robot
is already at the candidate pose. Thus this forecast is not necessarily the
same experiment as closing immediately. The validation report measures both
original recorded continuation and execution of the exact forecast proposal.

## Isolation and bounds

Native uses `mj_copyData`. The pinned WASM engine does not export that function;
the binding instead uses its engine-declared `mjSTATE_INTEGRATION` with
`mj_getState`/`mj_setState`. This includes time, positions, velocities, activation,
controls, solver warm start, external forces, equality flags, mocap, userdata,
plugin state and version-specific integration fields. Derived solver workspace
is recomputed by the first canonical step, not copied as authority. No
`mj_forward` is inserted between state restoration and that first dynamic step.
Geometry and FK scratch states also copy integration state, rather than dropping
mocap/equality state by copying positions alone.

If a host cannot supply an isolated integration copy, dynamic feasibility is
unavailable/unknown, never safe. The trusted WASM observation request is pinned
in full, including axes, gripper scope, frame and identity.

Forecast bounds are 513 geometric samples, 4096 contacts per sample, 15 simulated
seconds, 750 scheduler batches, and **10,000 actual physics steps**. The last
bound prevents tiny timesteps from making an ostensibly bounded query unbounded.
Budget exhaustion is unknown and has no physical-fault diagnostic. These limits
apply only to previews; live physical thresholds and execution are unchanged.

The browser handle's `integrationState()` returns a copied host-debugging vector
for isolation testing. It is not an agent tool or an authoritative observation.

## Credential-free validation

```sh
cargo fmt --all --check
cargo test --locked --workspace
cargo test --locked -p forma-service --features mujoco
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --manifest-path spikes/goose/Cargo.toml
./scripts/build-browser.sh
npm ci --prefix bindings/browser
node scripts/test-execution.mjs
node scripts/test-grasp-integration-state.mjs
python scripts/validate-grasp-feasibility.py target/debug/forma-service \
  fixtures/grasp-gantry/cases.json /new/native-results
node scripts/validate-grasp-feasibility.mjs \
  fixtures/grasp-gantry/cases.json /new/wasm-results
```

For frozen SO-101 recordings, supply a JSON array of cases with `id`, `fixture`,
`session`, `object_id`, and `expected` (`physical_fault` or `completed`). The
client replays the original prefix and queries before the first executed
closure. It proposes the currently measured TCP pose; this is external test
input, not a hidden runtime grasp coordinate.

`matched_execution: true` executes the exact opening, initially solved arm
targets and closure that the preview evaluated. `query_before_approach: true`
instead queries before the recorded final Cartesian approach, using that
recording's proposed pose, and is tested with matched execution. Optional
`proposal_overrides` are test inputs for negative gantry cases, not modifications
to fixture files. WASM rebinds revisions to its own physical timeline and reuses
the originally resolved invocation for duplicate request IDs; it does not
silently rerun duplicate actions.

Each case repeats the query, rejects malformed/stale/out-of-scope requests, and
checks unchanged live state. Fresh-runtime original/matched pairs additionally
establish deterministic prediction replay. Exact matched fault comparisons
ignore only the external request ID; measurements, time, revision, geometry and
authorized body identities must match.

## Reading accuracy

The report counts a **physical fault** as the positive class. Dynamic
`predicted_physical_fault` is positive and `completed_candidate_closure` is
negative; other dynamic/IK/unavailable outcomes remain unknown. Geometric
interference is evaluated as a conservative warning proxy, not a promise that
the physical guard will fault. Both its interference-only and broader
non-candidate warning rates are reported.

Do not conflate the original native labels, contemporaneous host continuation,
and matched-proposal outcomes. The existing engine pins differ: native MuJoCo
3.3.7 and WASM MuJoCo 4.1.0. Numerical differences and host-specific outcomes are
retained. These tests establish conditional simulation prediction, not an
autonomous task-success rate or real-world grasp guarantee.
