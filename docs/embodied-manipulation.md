# P3.2–P3.5: canonical manipulation primitives

Tracks #52; builds on merged #56. Native execution only for now; shared IK math and contact completion are in forma-core. WASM continues using the existing task scheduler; browser scratch FK and body contact parity are outstanding.

## Run the reference integration

Use OpenForma's existing pinned SO-101 download procedure (see OpenForma docs/so101-pick-place.md). The preparation script consumes that asset directory without invoking its separate execution runtime.

```sh
python scripts/prepare-so101-manipulation.py ../OpenForma/examples/control_studio/generated/so101 /tmp/so101-forma
cargo build --locked -p forma-service --features mujoco
python scripts/test-so101-manipulation.py target/debug/forma-service /tmp/so101-forma /tmp/so101-reference.json
```

The Python preparation step requires mujoco==3.3.7 and uses it only for compiled model metadata. Native Rust owns every physics step. Preserve logs and report failed attempts. The reference sequence is intentionally scripted to isolate the physical integration from model behavior; it is not evidence of general-purpose agents.

## Protocol

The trusted configuration pins the TCP site, allowed Cartesian axes and a package-declared joint action in `cartesian: {site, axes, action_id}`. The observation scope authorizes these axes and site. Gripper axes are excluded from IK. Cartesian requests use scene meters and optional unit tool-Z direction; no task-specific robot names in the solver. `check_reachability` uses disposable scratch FK, never steps live physics, and reports failure to find a local solution (not a mathematical unreachability proof).

`move_end_effector` takes the same action identity as dispatch, with empty parameters, plus position_scene_m and optional tool_z_scene. The service solves and maps the result into the existing package action, validates through the shared scheduler, and caches accepted request mappings for idempotent retry. Measured TCP error and direction error are reported separately from joint-action completion. Joint-interpolated motion is not guaranteed straight or collision-free; do not treat reachability as a collision certificate.

`set_gripper` takes an authorized package action targeting only scoped gripper axes. A grip handler requires sustained positive forces for two distinct contact pairs sharing one geometry/body; it does not require the servo to reach a fully closed angle. Body-pair contact forces are accumulated from real native geom contacts. The host must authorize both sides; zero is valid only for complete contact observations with known participants. Contact completion alone does not prove stable grasp. The initial fixture closes on a host-declared target cube; generalized target selection and robust jaw group semantics remain future work.

## Validation gates before live manipulation

- Compile and format, pass all existing core/native/WASM tests; prove no regressions.
- Confirm the fixture's cross-language configuration hash, pinned geometry, axis units and physical limits.
- Demonstrate unreachable goals and stale requests cannot mutate live state; exact Cartesian retries do not step twice.
- Verify actual SO-101 motion, bilateral sustained contact, lift, transport and release. The current reference uses a flat target and does not establish independent final settling dwell; extend with measured velocities and settle criteria before claiming complete manipulation.
- Improve convergence if real SO-101 targets fail; do not weaken physical constraints, teleport, weld, or add hidden scripted task logic.
- Wire generic operations into the Goose harness and run live, seeded trials only after reference validation. No current authenticated SO-101 trial is claimed.

The fixture geometry comes from pinned upstream Menagerie assets, with the reference tabletop cube and target. Jaw asset bounding boxes are provisional metadata; compute them from real meshes before using them for planning. No physical hardware accuracy claim.
