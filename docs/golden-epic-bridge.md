# P12 — assemble and proof-load a second fixture

The [P11 locator](golden-epic-locator.md) aligns two supplied spacers.
They stay on the bed and become the feet's bearing surfaces for a new
bridge fixture. The output is a gravity-seated assembly of those two
spacers and a supplied 40 g rail. A separate 30 g weight tests the bridge
and returns to stock. The original locator stays installed throughout.

## Planning and physical evidence

The [specification](../fixtures/production/locator/bridge.json) declares
the goal, stock geometry, mass and acceptance limits. The extra bodies
change the scene configuration, so the host first reruns [locator
verification](../evidence/golden-epic/bridge/verification.json) with both
the center coupon and missing-stop control. The coupon stays in the scene
and never counts toward production.

The host supplies three capabilities. Rust searches the unordered
catalog from the current stock, projects intermediate operations and
reserves the selected first operation. The host reconciles actual results
and requests a fresh plan after each release.

| Capability | Physical precondition and result |
| --- | --- |
| Align a spacer | The verified locator holds a blank under the P11 lateral pull. The blank must remain aligned on release. |
| Seat the rail | Both spacers must be inside their measured position bounds with land support. The gripper places the rail at the midpoint of the observed support centers. Each foot must bear on its own spacer. |
| Proof-load the bridge | Both foot contacts and both land contacts must be present. The gripper places the weight, withdraws, then removes and returns the weight. Only a passing unloaded inspection credits the finished tool. |

The service checks position and contact prerequisites against native
feedback when reserving a dependent operation. The runner deliberately
claims aligned stock before alignment and an assembled bridge before
seating. Both reservations must fail. The same exclusive locator lease
mechanism covers each operation. The bridge remains an output in this
scene. Exposing it as a separately reservable tool for a future job
requires another capability definition.

## Acceptance and scope

Three 0.6 s observation intervals cover seating, loading and release.
Both feet must carry at least 35% each of the expected total weight.
Combined reaction and proof-weight contact must be within 0.04 N of
their targets. Bridge position error must stay within 0.75 mm and tilt
within 0.5°. Residual displacement after unloading must stay within
0.20 mm. The checker re-scores the recorded observations and rejects
missing samples, an absent weight and loss of either foot's contact.

The [recorded batch](../evidence/golden-epic/bridge/batch.json) contains
body digests, proposed routes, rejected claims, inventory, contact
ranges, pose errors and replay evidence. These are simulated rigid-body
measurements for one vertical load. They establish no hardware load
rating, material strength, fatigue life or unique dependence on the
original locator. No cutting, welding or independent relocation of the
assembled bridge is modeled.

## Reproduce

Use the Linux MuJoCo setup from [goose-spike.yml](../.github/workflows/goose-spike.yml)
and fresh output directories.

```sh
cargo build --locked --release -p forma-service --features mujoco
binary=target/release/forma-service
python scripts/verify-locator.py "$binary" /tmp/bridge/verification --batch fixtures/production/locator/batch.json --tooling fixtures/production/locator/bridge.json
python scripts/produce-spacers.py "$binary" /tmp/bridge/verification /tmp/bridge/run
python scripts/check-bridge.py /tmp/bridge/verification /tmp/bridge/run
python scripts/produce-spacers.py "$binary" /tmp/bridge/verification /tmp/bridge/repeat --compare-trace /tmp/bridge/run/production.json.gz
```

Each production run replays the original assembly and verification into
a fresh native process. The subsequent operations use that process without
resetting physics. CI retains the pinned inputs, traces and reports in
`golden-epic-bridge` for 14 days.
