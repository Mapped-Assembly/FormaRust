# P3.2–P3.5: canonical manipulation primitives

Tracks #52; builds on merged #56. Rust owns model-independent IK, action validation,
contact completion, bounded holding and all execution state. Native and WASM
provide only MuJoCo ABI adapters, including disposable scratch FK and body-contact
and velocity measurements. PR #57 remains draft for review; no live LLM inference
is part of these physical reference tests.

## Run the reference integration

Use OpenForma's existing pinned SO-101 download procedure (see OpenForma docs/so101-pick-place.md). The preparation script consumes that asset directory without invoking its separate execution runtime.

```sh
python scripts/prepare-so101-manipulation.py ../OpenForma/examples/control_studio/generated/so101 /tmp/so101-forma
cargo build --locked -p forma-service --features mujoco
python scripts/test-so101-manipulation.py target/debug/forma-service /tmp/so101-forma /tmp/so101-reference.json
```

The Python preparation step requires mujoco==4.1.0 and uses it only for compiled model metadata. Native Rust owns every physics step. Preserve logs and report failed attempts. The reference sequence is intentionally scripted to isolate the physical integration from model behavior; it is not evidence of general-purpose agents.

## Protocol

The trusted configuration pins the TCP site, allowed Cartesian axes and a package-declared joint action in `cartesian: {site, axes, action_id}`. The observation scope authorizes these axes and site. Gripper axes are excluded from IK. Cartesian requests use scene meters and optional unit tool-Z direction; no task-specific robot names in the solver. `check_reachability` uses disposable scratch FK, never steps live physics, and reports failure to find a local solution (not a mathematical unreachability proof).

`move_end_effector` takes the same action identity as dispatch, with empty parameters, plus position_scene_m and optional tool_z_scene. The service solves and maps the result into the existing package action, validates through the shared scheduler, and caches accepted request mappings for idempotent retry. Measured TCP error and direction error are reported separately from joint-action completion. Joint-interpolated motion is not guaranteed straight or collision-free; do not treat reachability as a collision certificate.

`set_gripper` takes an authorized package action targeting only scoped gripper
axes. The generic `close_gripper` fixture action takes a gripper position, not an
object identity. Its `completion.bilateral` contract declares two disjoint jaw
body groups, eligible scene bodies and a positive per-side normal-force threshold.
The core dynamically identifies the contacting body and requires the **same**
candidate to satisfy both sides throughout the completion dwell. Unknown/missing
contact telemetry is not treated as absence. Repeated participants are rejected.
The scene-level `gripper_contact` declaration exposes measured side forces for
each scoped candidate, including known zeros. `grasped_object` remains unknown:
instantaneous contact is not a stable-grasp claim.

`wait` accepts `epoch`, `expected_revision` and `seconds` in `(0, 2]`. It requires
an idle, non-faulted runtime and advances the same canonical physical step and
validation path while keeping actuator controls unchanged. Every step updates the
revision, so retrying the same stale wait cannot execute twice. It does not sleep
wall time, reset positions, bypass guards, or release grip controls.

Rust converts a requested duration once: round up to a whole timestep, except
at the two-second simulated ceiling where the last representable tick at or
below two seconds wins. A positive sub-tick request advances one tick; requests
above two seconds, nonpositive/nonfinite durations, or more than 100,000 ticks
are rejected before stepping. Native `live hold SAVE TICKS NEW_SAVE` takes
an exact integer tick count (1–100,000 and at most two simulated seconds),
with no duration round trip. For example, a two-second wait is 1000 ticks at
2 ms and 666 ticks at 3 ms on both hosts.

Native `record_observations` and browser `waitRecorded` schedule at most
100 nominal 20 ms observations, including the end, at integer tick offsets
`ceil(i * ticks / samples)` for i = 1 through samples. The count is the duration
rounded up to nominal 20 ms intervals, limited to the number of ticks.
Studio's 1–100 Hold samples means one duration of samples / 50 seconds, not
a sequence of independently rounded waits. Neither recording nor observation
count changes the accepted physics ticks, controls or checkpoint cursor.

Object observations include actual linear and angular speed magnitudes.
The scripted integration client independently verifies physical lift, continuous
recorded bilateral contact/retention in transit, release, and 0.5 simulated seconds
of low linear/angular speed at the destination. These conditions are in the
reference client, not a hidden runtime pick-and-place sequence.

`record_observations: true` on a native action optionally retains scoped measured
samples at a nominal 20 ms cadence while it runs. These samples drive the evidence-only GIF
renderer; it never advances the live simulator or invents intermediate frames.

## Browser / WASM

`openRuntime(files, packagePath, null, wasmOptions)` constructs a persistent
interactive instance. `checkReachability(request, goal)` allocates scratch MuJoCo
data and calls the same Rust `ik::solve_scoped`; `dispatch(action)`,
`setGripper(action, request)`, `wait(epoch, revision, seconds)` and `observe(request)`
use the same Rust execution contracts as native. The reference client maps solved
axes into package parameters and dispatches them; the browser does not yet offer
the native convenience `move_end_effector` JSON operation or its resolved-request
cache. This host convenience difference does not add a second solver or scheduler.

Keep pinned configuration JSON bytes intact at the WASM boundary: JavaScript
parse/stringify can turn a Rust/Python `1.0` into `1`, invalidating its content hash.

## Validation gates before live manipulation

- Compile and format, pass all existing core/native/WASM tests; prove no regressions.
- Confirm the fixture's cross-language configuration hash, pinned geometry, axis units and physical limits.
- Demonstrate unreachable goals and stale requests cannot mutate live state; exact Cartesian retries do not step twice.
- Verify actual SO-101 motion, bilateral sustained contact, lift, transport,
  release and independent measured settling dwell. Test changed placements and
  the XYZ gantry fixture with different names, units, geometry and joint types.
- Improve convergence if real SO-101 targets fail; do not weaken physical constraints, teleport, weld, or add hidden scripted task logic.
- Wire generic operations into the Goose harness and run live, seeded trials only after reference validation. No current authenticated SO-101 trial is claimed.

The SO-101 geometry comes from pinned upstream Menagerie assets. SO-101 joint
names, neutral angles, source/target coordinates and provisional jaw asset envelopes
belong to the fixture authoring script, never to the solver. Do not use the
provisional jaw envelopes for collision planning. The second manipulator is a
declared synthetic XYZ gantry with two sliding jaw actuators; it is not hardware.
Neither test establishes a collision-free Cartesian path planner, arbitrary
orientation control, a container-placement task or real-world hardware accuracy.

```sh
# Additional placements (initial scene authoring only; never live pose mutation):
python scripts/prepare-so101-manipulation.py SOURCE /tmp/so101-variant \
  --cube-xy .21 .015 --target-xy .22 -.08
# Optional second eligible free body: --distractor (the command still selects no object).
python scripts/prepare-gantry-manipulation.py /tmp/gantry-forma
python scripts/test-so101-manipulation.py target/debug/forma-service /tmp/gantry-forma /tmp/gantry.json
node scripts/test-manipulation-wasm.mjs /tmp/gantry-forma /tmp/gantry-wasm.json
python scripts/render-manipulation-evidence.py /tmp/so101-forma /tmp/so101-reference.json /tmp/so101.gif
```

The optional evidence renderer requires Pillow and a working MuJoCo offscreen
OpenGL backend (the validation host used EGL). The model is loaded solely for
rendering recorded joint/body states; it does not supply new physical evidence.
