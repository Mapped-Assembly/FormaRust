# Surface acceptance bench

Run the pinned [#192](https://github.com/Mapped-Assembly/FormaRust/issues/192)
comparisons offline. Open the generated HTML, choose the part and switch
between **Original** and **Edited**. Change detail level, drag the light or
choose **Sweep light**. The two 1024 × 768 buffers share camera, scale and
light. **Rejected edits** shows the actual Rust diagnostic. **Save STEP**
exports the modeled geometry. **Save case** retains the stock recipe and
the optional physical operation for **Reopen case**.

## Reproduce

From the repository root use Rust with wasm32-unknown-unknown installed,
wasm-bindgen CLI 0.2.108, Node and Python 3.11 or later. Install the independent
CAD reader only for the exchange check. Run Python without optimization so
assertions remain enabled.

```sh
npm ci --prefix bindings/studio
python -m pip install playwright cadquery-ocp-novtk
python -m playwright install chromium
python scripts/surface/prepare.py target/surface192
cargo run --locked -p forma-core --example surface_acceptance -- target/surface192
cargo build --locked --profile release --config 'profile.release.opt-level=1' -p forma-wasm --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir target/optimized target/wasm32-unknown-unknown/release/forma_wasm.wasm
node bindings/studio/build-surface-acceptance.mjs target/optimized target/surface192
python scripts/surface/verify.py target/surface192
python scripts/surface/exchange.py target/surface192
```

Pass `--chromium /path/to/chrome-headless-shell` to the browser check for a
local installation. With the #191 web binding also run
`node scripts/surface/check-stock.mjs target/optimized target/surface192`.
The standalone page and the primary checks do not need GLB support.

## Inputs and gates

[Dimensions and tolerances](../fixtures/surface-recipes/benchmarks.json)
and [additional run limits](../fixtures/surface-recipes/acceptance.json)
are inputs. The key suffixes are edit index and detail index, both zero-based.
The generator reads pre-existing CAD inputs, including the separate #190
grip pattern. This exercises reuse across models. The grip is not a blind
submission by an independent contributor.

| Support | Original → edited | Check |
|---|---|---|
| 60° armor sheet, 100 mm tall | R120 → R150, opening offset 10 → 18 mm | 2 mm along the mid-height arc, clipping at the new opening and clearance at the old one |
| Round pump cover, 12 mm high | R45 → R55 | 2 mm on the end cap and one 3 mm wide, 1.5 mm deep circumferential groove |
| Grip, 110 mm tall | R16 → R18 | 2 mm along the generator, matching samples at U=0 and U=1, six 3 mm bands raised 1.5 mm |

The rational trim uses the inverse arc-length map at its horizontal extrema,
with 6 mm axial and arc half-widths. It approximates a circle on the developed
surface. Probes bracket each horizontal edge at ±0.05 mm. The curvature
and opening change together. The grip uses an axial periodic signal, with
the sampled seam at its origin. The seam check does not prove arbitrary
circumferential pitches tile around the cylinder.

The two passes use 128² and 256² Rust material tiles. Sheet chord
tolerances are 0.2 and 0.05 mm. Solid detail retains the kernel's fixed
display tessellation and exact STEP sections in both passes. Compare
positions, frames and channels numerically, then compare native versus
browser mesh and tile renders using the same orthographic rasterizer at
0°, 45° and 90° azimuth and 45° elevation. The 8-bit mean absolute RGB
error limit is 2 per view. Each pair must change at least 500 pixels by
more than three red levels. This detects blank comparisons. It is not
an independent photometric reference. The PNG captures show the 45° view.

Pitch tolerance is 0.02 mm, anchor drift 0.05 mm, seam gap 0.01 mm and
maximum numeric sample difference 1e-6. Closed-form volume is
π[R²H + count × width × ((R + signed depth)² − R²)]. Compare native and
browser mass within 1e-9 kg. Rubber describes appearance only. Solid
mass uses the workbench default aluminum density. Validate axial extents,
land radii, widths and spacing from collision XML. This is a section check,
not a dynamic contact test.

## Boundaries

A downstream detail replaces its parent body. Keeping the parent finish
would leave an unresolved reference, which both runners require Rust to
reject. The saved case pairs a stock document with a distinct operation.
The comparison viewer projects the evaluated stock tile onto the resulting
mesh using the support coordinates. This does not establish persistent
attachment to new faces. STEP contains physical geometry only. Stock GLB
omits downstream features. Non-planar sheet GLB export is expected to fail.
The open sheet has no mass or cut depth. The benchmark measures the
physical groove on the pump, not a recessed armor line.

The report records times from navigation to Ready, case selection to Ready
and synchronous relighting of both buffers. The limits are 8 MB for HTML,
30 s cold, 15 s per rebuild and 2 s per lighting update. These are regression
limits, not interactive frame-rate targets. A budget miss fails the run after
writing the measurements. Numerical or exchange failures stop immediately.
