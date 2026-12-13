# Golden Epic P11.1 — assemble a twin-stop locator

[Issue #82](https://github.com/Mapped-Assembly/FormaRust/issues/82) covers
assembly in simulation. The resulting fixture is **unverified** and unavailable
to the production planner as a tool. Load testing belongs to #83.

## Design and inputs

The [order](../fixtures/production/locator/order.json) starts with a fixed,
pre-machined bed and two loose 40 g stops on the floor. A single XYZ gantry
has a two-jaw gripper. P11.1 assumes the stops and bed are supplied parts.
The intended downstream workpiece is a 38 mm wide, 12 mm tall spacer blank.
It would enter from an open end along the central land, beneath the lifting
lips. The stops are intended to constrain X travel only.

Each stop has an 18 × 42 × 11 mm rectangular key. The bed has two 10 mm deep
pockets with 0.75 mm clearance per side. The key bottoms on the deck. Gravity
retains each independent free body, with no weld or post-start pose editing.
The nominal 40 mm face gap gives the blank 1 mm per side when centered.
Pocket clearance, tilt and load can change that gap. The assembly check
establishes no working-load rating or positioning accuracy under load.

The original flat sides allowed vertical slip during transport and the
trajectory preview predicted rim contact. Adding lifting lips supported each
stop on the pads. A 9 mm lip interfered with withdrawal beside the first stop.
The final design uses 6 mm projections without changing gripper force or
penetration limits.

## Execution and evidence

The capability catalog offers each stop for either pocket. The existing Rust
planner receives measured stock and two required occupied sockets. It chooses
one placement at a time. The P10 gantry controller resolves each destination
from the observed bed frame, previews Cartesian moves and compares measured
stock to the expected transformation before planning again. Stop IDs and
empty sockets leave loose inventory only when the measured joint is seated.

The [recorded assembly](../evidence/golden-epic/locator/assembly.json) includes
body identities, source digests, poses, velocities, contacts and stock history.
The measured support was 0.3924 N per key. The observed center errors were
about 0.080 mm against a 0.5 mm limit. The scorer requires a bilateral lift
of at least 35 mm per stop, independent deck support, released jaws, minimum
50 mm TCP withdrawal and at least 0.5 s of stable measurements. It also checks
the stock ledger against observations and requires successful native replay.

## Reproduce

Use the native Linux build and MuJoCo 3.3.7 library setup in
[goose-spike.yml](../.github/workflows/goose-spike.yml). From the repository
root, choose a fresh output directory.

```sh
cargo build --locked --release -p forma-service --features mujoco
python scripts/assemble-locator.py target/release/forma-service /tmp/locator
```

The CI artifact `golden-epic-locator-assembly` contains the initial package,
resolved order, compressed session and report. The process exits after replay.
For #83, retain the live native process after assembly or replay the recorded
commands into the pinned starting package before applying a test load.
The report alone cannot restore native solver state.

## P11.2 — verify lateral alignment in simulation

[Issue #83](https://github.com/Mapped-Assembly/FormaRust/issues/83) tests one
light +X alignment operation. The [protocol](../fixtures/production/locator/load.json)
defines the operating point and thresholds before the run. This is a simulated
test condition chosen for the example. It establishes no hardware rating,
reverse-load capacity, machining capacity or repeated-use result.

The verification package starts with a free 20 g, 38 × 32 × 12 mm blank
centered on the land. Shorter 10 mm pads keep their original upper faces and
clear the blank during assembly. The fixture geometry and loose stops are
unchanged. Assembly runs again with this package and the same native process
continues into the pull. The #82 session has a different configuration digest.
This test assumes a preloaded blank and does not demonstrate feeding.

A MuJoCo spatial tendon runs from the blank center through an ideal fixed guide
to the gantry TCP. It represents a test cable with no collision geometry.
The gantry takes up slack and stretches the cable. For each sample the scorer
adds the two measured segment lengths, subtracts 380 mm slack, clamps at zero,
multiplies by 20 N/m and projects tension along X toward the guide. The jaw
contact force comes independently from native contact feedback.

Score the 0.6 s hold starting at motion completion, including both endpoints.
Require samples at most 21 ms apart. Every sample must meet all limits.

| Quantity | Acceptance |
| --- | --- |
| X pull | 0.52–0.64 N |
| Blank center relative to bed center along X | ≤ 2.2 mm |
| Vertical change from settled baseline | ≤ 0.5 mm |
| Total angular deviation from nominal | ≤ 1° |
| Blank on land, blank against right jaw, right key on deck | ≥ 0.1 N each |

The control requests only the left socket and leaves the other stop on the
floor. Both runs use the same model and commanded pull endpoint. Excess
travel fails even when the moving blank unloads the spring. Otherwise an
out-of-band load is inconclusive. Incomplete observations, identity errors
or failed replay cannot qualify the fixture. A regression check drops one
interior sample and requires an inconclusive verdict.

Run with the same native build and library setup as above.

```sh
python scripts/verify-locator.py target/release/forma-service /tmp/locator-load
```

The [verification record](../evidence/golden-epic/locator/verification.json)
includes the assembled instance, limits, observed ranges, violations and
replay results. CI retains both pinned packages, resolved orders, reports and
compressed command traces in `golden-epic-locator-load` for 14 days.
Session hashes cover the uncompressed JSON bytes. Tool registration remains
disabled pending #84.
