# Inspect a protected sweep

[Issue #363, M5](https://github.com/Mapped-Assembly/FormaRust/issues/363)
adds one read-only clearance inspector to Studio, the CAD Workbench and
standalone HTML. The inspector calls the Rust [continuous sweep](non-penetration-sweeps.md)
in WASM. It never advances the live machine or changes a CAD project.

## Review a decision

1. Choose **Clearance** in Studio or **Inspect clearance sweep** below
   Interference in Workbench. The rotating plate opens as a reference.
   The Workbench volume result still describes the current design at rest.
2. Choose **Open sweep** for a JSON object with `scene` and `request`,
   exactly as accepted by `forma-service verify-sweep`. A saved screenshot,
   cached report or unprotected CAD document cannot substitute for the input.
3. Select **A** or **B** to identify that rule's physical surface, feature,
   triangle and world XYZ point. **Inspect gap** zooms to both points.
   Drag to orbit, Shift-drag to pan and scroll to zoom. **Fit view**
   returns to the assembly. The buttons keep the authored A/B order even
   when the report's sorted `surface_ids` list is reversed.
4. Scrub normalized time from 0 to 1 to inspect the requested path.
   **Safe limit** and **Witness** select the certified prefix and the
   obstructed sample respectively. A pose beyond the safe prefix is
   diagnostic only. Moving the slider does not change the report.
5. **Report ↓** downloads the full sweep JSON. In the offline Studio build,
   **HTML ↓** packages the selected input and WASM into a single file.
   Reopening it offline recomputes the decision. The command below can also
   package several inputs into a single file with a case selector.

| Decision | What the inspector shows |
| --- | --- |
| Verified | The whole interval passed. A separate static calculation shows the closest active pair at the endpoint only. It gives no minimum over the path. |
| Blocked | The first-limit bracket, safe prefix, limiting rule and reason. The marked points and gap belong to the upper, rejected side of the bracket. |
| Unresolved | The first incomplete proof and its cause. Missing witness points and measured gaps stay blank. No advance is granted. |

The renderer receives world-space triangles from `Scene::inspection_meshes`.
This uses the verifier's interpolation, parent transforms, units and deformation
channels even for hidden instances. Meshes and points use the original triangle
surfaces before any shell offset. The reported free gap includes the declared
shell thicknesses. A dash also covers cases such as interior overlap where the
solver defines no scalar gap. Invalid or stale inputs disable export of any
previous result. These are geometric observations, independent of contact forces.

## Reproduce locally

Use the [native and browser toolchain](non-penetration-replay.md#reproduce-the-comparison)
and Playwright Chromium. The default service build suffices for these geometric
queries. Start at the repository root in Bash.

```sh
cargo build --locked -p forma-service
bash scripts/build-studio.sh target/agent-studio.html
out=target/clearance
export AEGIS363_REPLAY_OUT="$PWD/$out/inputs"
cargo test --locked -p forma-core --test aegis363 replay_inputs
cargo test --locked -p forma-core --test sweep
node bindings/studio/build-clearance.mjs "$out/inspection.html" \
  fixtures/non-penetration/rotating-plate.json "$out"/inputs/pilot-*.json
sha256sum target/debug/forma-service bindings/browser/pkg/forma_wasm_bg.wasm \
  target/agent-studio.html "$out/inspection.html" > "$out/build.sha256"

python scripts/aegis363/panel_fixture.py "$out/panel"
node scripts/aegis363/check-panel.mjs "$out/panel"
python scripts/aegis363/verify_inspector.py target/agent-studio.html \
  "$out/inspection.html" "$out/panel" "$out/browser" --aegis "$out/inputs"
sha256sum --check "$out/build.sha256"

node bindings/studio/build-clearance.mjs "$out/FormaRust-Clearance-Inspector.html" \
  "$out"/panel/panel{,-clear,-unresolved}.json fixtures/non-penetration/rotating-plate.json \
  "$out"/inputs/pilot-*.json "$out"/panel/panel-renamed{,-clear,-unresolved}.json
```

The [execution workflow](../.github/workflows/execution.yml) uploads
`clearance-inspection` with the standalone files, build hashes, input digests,
per-case reports, recovery evidence and browser screenshots. Tests compare
downloaded reports with native output using the [M4 bounds](../fixtures/non-penetration/replay-policy.json).
Chromium exercises the WebGL 2 path using SwiftShader and the Workbench CPU
depth buffer with WebGL disabled. Tests also force context loss, reopen a
Studio export offline, reject a stale revision and check the phone layout.
This tests both rendering implementations without requiring a physical GPU.

## Independent robot-panel trial

The [fixture generator](../scripts/aegis363/panel_fixture.py) starts with
the panel already attached to a gantry robot's vacuum bar. One commanded
carriage frame carries the drive, ram, bar, two pads and panel. All seven
moving solids are tested against six external solids for 42 protected pairs.
The fixture moves on a separate slide. This is kinematic clearance with
rigid mounts. Internal mount pairs, the guide bearing and suction forces
are outside the model.

The panel's leading X face in millimetres is `−205 + 760u`. The fixture
starts at X = 25 mm, with overlapping Y and Z ranges. Both endpoints fit.
The midpoint intersects. The first 2 mm limit is exactly `u = 0.3`.

| Trial | Expected evidence |
| --- | --- |
| Obstructed transfer | Bracket [0.29999542236328125, 0.3000030517578125]. The held gap is 2.003479 mm. The rejected witness gap is 1.997681 mm. |
| Retry while obstructed | No drift or change in accepted state. |
| Withdrawal and recovery | Move the fixture +12 mm in X and +160 mm in Z. Verify the withdrawal, then carry the same attached panel to the original target without resetting. |
| No triangle queries available | Unresolved with no witness, no advance and no state change. |

The [intervention test](../scripts/aegis363/check-panel.mjs) uses the same
editor from the first request through recovery. It repeats with renamed
entities and reversed tables, comparing decisions, pair correspondence,
witnesses and work counts. The Aegis examples separately inspect controlled
crossings of the original Pilot 01 forearm and chest faces and Pilot 02
rear plate and forearm faces. They do not certify a corrected full gait.
