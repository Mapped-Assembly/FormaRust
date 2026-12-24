# PR4 radial piston pump in Forma Studio

This is a dimensioned reconstruction of Bosch Rexroth **PR4-1X/0,63-700WA01M01** (R900345609).
It exercises the installation interfaces, a contact-driven radial mechanism and ideal swept
volume. It is unsuitable for manufacturing, pressure rating or equipment selection.

## Drawing and scope

- [Bosch Rexroth RA 11260, August 2017, PDF](https://www.pressoil.it/share/download/050054400-1548673128bosch-rexroth-pr4-1-pump-pompa-ra11260.pdf#page=6)
  shows the section on p. 3, technical data and characteristics on pp. 4–5 and the
  one-pressure-port arrangement on p. 6.
- [Orderable configuration R900345609](https://buyrexroth.com/product/R900345609)
  selects the cylindrical drive, three elements and one common discharge.

The rear face is Z = 0 mm. Positive Z points toward the drive end. The table records
the interpretation of the installation drawing used by the independent check.

| Feature | Nominal mm | Representation |
| --- | --- | --- |
| Case and mounting face | Ø110, Z = 60 | Circular rear and front plates, four arc sections around port flats |
| Pilot | Ø50 h8 to Z = 69 | Turned register with estimated chamfer |
| Shaft | Ø14 f6, 26 beyond pilot | Keyed section, 5 wide key, 16 over key |
| Front pattern | Ø63 and 56 square | Four M6 positions with Ø5 pilot bores 10 deep, four simplified recessed heads |
| Pressure P | Z = 30, G 1/4, 12 deep | Smooth Ø11.8 bore and stepped seat |
| Suction S | Z = 38, G 1/2, 14 deep | Smooth Ø19 bore and stepped seat |

The model uses nominal diameters. No thread helices, fit limits, GD&T or buried Woodruff
key profile are encoded. The drawing does not reveal the full casting or valve train.
The 40 B-reps include partitions of the casing and shaft. Their count does not represent
a factory bill of materials. Port flats, casing sections, bearings, seal, fastener
details, cylinder profiles, gaps and materials are approximations. Estimated mass is
3.31 kg versus the published 2.6 kg. The model omits internal galleries and physical
check-valve parts. Springs act through the slide joints. No spring wire is exported.

## What the benchmark measures

Rust builds the stock, cuts, placements, STEP, display meshes, inertia and pinned
machine files in the browser. The worker feeds this case to Forma's normal Rust/WASM
execution path with MuJoCo 4.1.0. A single position actuator drives the eccentric.
None of the pistons has an actuator. Axial motion is constrained to three guides 120°
apart. Each shoe touches a shared sphere with the same radial support as the cylindrical
race in the plane of motion. The pads are frictionless and the return stiffness is
2 N/mm with 6 mm nominal preload. The motor, spring parameters, bearings, no-gravity
condition and solver compliance are modeling choices. Only shoe contacts enter the
dynamics. The guard checks the measured projection from eccentric center to shoe center
against 16 mm with −0.04/+0.02 mm allowance at every 125 µs physics step.

Assuming an 8 mm piston, the 630 mm³/rev specification sets the throw to
630 / (6 × π × 4²) = 2.08891 mm. The nominal stroke is twice that value.
The dashboard integrates positive increments of each measured shoe position times
piston area. It splits at measured shaft crossings and omits the first two turns and
the final turn. An ideal check valve counts outward travel as discharge. At 1,450 rpm
the nominal geometric flow is 0.9135 L/min. Agreement checks motion and integration
against a calibration input. It cannot predict efficiency or delivery at pressure.
There is no fluid solver, leakage, cavitation, pressure load or hardware test.

The [recorded offline test](../evidence/studio/pr4.json) ran through 1,450 revolutions
plus settling. It measured 0.630509 cm³/rev across 1,447 full turns. All three shoes
remained loaded. Peak numerical penetration was 0.02866 mm. The earlier 250 µs trial
with stiffer springs briefly lost contact. Playback defaults to slow motion so individual
strokes are visible. The speed menu controls pacing only. Wall time varies by computer.

## Reproduce

Use the [Studio build prerequisites](studio.md). Playwright with Chromium is required
for the browser test. The optional independent import test uses cadquery-ocp 7.8.1.1.
Open Cascade is absent from the generator, runtime and standalone page. Use fresh
output directories for each test.

```sh
bash scripts/build-studio.sh
node bindings/studio/pump/build.mjs target/forma-pr4.html
cargo run --locked -p forma-core --example pr4 -- target/pr4-native
python scripts/verify-pr4-browser.py target/forma-pr4.html target/pr4-browser --full
python scripts/verify-pr4-step.py target/pr4-browser target/pr4-native
```

Open the HTML directly with WebGL 2. Switch between Housing, Cutaway and Drive, orbit
by dragging, and use Pause to inspect the current tick. Export STEP always downloads
the assembled home pose, even if parts are hidden or the motor has advanced.
The browser test starts offline, checks for HTTP requests and page errors, pauses,
switches views, captures screenshots, downloads the files and resumes. Omit
`--full` for a short run.

The independent check compares the exact browser and native STEP bytes before reading
the file, rejecting parser or transfer diagnostics, checking closed shells and solid
validity, comparing volume, centroid and rotated inertia tensors, and measuring the
interfaces. Bounding boxes prune disjoint pairs. Exact Boolean common volume above
0.000001 mm³ fails the check. After home, the test repositions imported solids every
30° according to the ideal eccentric, including all three pistons' dead centers.
Those samples do not certify continuous collision clearance or manufacturing tolerances.
