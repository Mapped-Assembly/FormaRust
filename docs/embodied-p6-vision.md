# P6.2 — Optional scoped still images

Goose starts with [structured perception](embodied-p6-perception.md). To
enable vision, append `--vision` to the generic `live_reasoning --session` or
`--settled-session` command, or pass it to `scripts/run-embodied-p5.py`.
Use a vision-capable model. This permits sending the scoped image to the
configured inference provider. The ordinary live-run approval, credential,
feasibility and allocation requirements still apply.

| Top | Oblique |
| --- | --- |
| ![Top view of the SO-101 and three blocks](embodied-p6/top.png) | ![Oblique view of the arm, bin and blocks](embodied-p6/oblique.png) |

These are native camera outputs from the frozen A/5108 scene at revision 0.

## Tool contract

After an explicit `observe`, request `capture_image({"view":"top"})` or
`capture_image({"view":"oblique"})` only when the structured state leaves
a visual question open. The metadata receipt identifies the measured revision,
view, model-world screen axes, scale, size, SHA-256 and capture time. The next
authorized inference receives one PNG image. Goose excludes the echoed image
from later conversation history. The session trace and optional journal retain
pixels for audit. Handle those files as scene data.

The host allows four native attempts per session, one pending frame at a time,
and at most 512 KiB of PNG data per frame. Attempts consume the ordinary tool
budget. The host blocks movement while a frame is pending. A capture cannot
advance time, refresh motion authority or replace an observation. The native
process requires the separate host switch `--scoped-vision` and checks the
session epoch and live revision. No tool accepts files, URLs or scope overrides.

## What the image shows

A CPU depth buffer projects the compiled MuJoCo mesh and primitive geometry
at its current pose. The camera auto-fits named shapes in the host's
`scope.geoms` in visual groups 0–2. Only grant vision when this list is
appropriate for visual disclosure. Both views are 448 × 336 orthographic
projections. Top looks down model Z. Oblique looks from negative Y and
positive Z. Screen right is model X. Use the observation frame mapping to
interpret model coordinates in the scene.

Planes, height fields, signed distance fields, hidden groups, unnamed shapes
and zero-alpha geometry are omitted. Remaining geometry uses opaque, flat
shading without textures. Projection is bounded to 900,000 triangles and
24 million candidate pixels. A missing object in the image cannot establish
clearance, contact, grasp or support. Use fresh structured evidence.

## Credential-free validation

After the [native planning checks](embodied-p5.7-settled-planning.md), with
their output in `/tmp/p57` and the same native library environment, run

```sh
mkdir -p /tmp/vision
export FORMA_TEST_BINARY="$PWD/target/release/forma-service"
export FORMA_CAMERA_FIXTURE=/tmp/p57/prepared/A/5108/fixture
export FORMA_CAMERA_RECORD=/tmp/vision/session.json
cargo test --locked --manifest-path spikes/goose/Cargo.toml --bin live_reasoning scoped_camera_to_provider_payload -- --ignored
python scripts/check-embodied-vision.py
```

The test builds an OpenAI Responses request locally and verifies its image
content. It sends no requests. The check narrows geometry scope, verifies
the PNG hashes and replays all captures on a fresh instance. The workflow
exports both views and `metrics.json`. Capture time includes native round-trip
and journal overhead. PNG bytes and timing do not estimate billed tokens.
