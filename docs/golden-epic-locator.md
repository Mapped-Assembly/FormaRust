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

## P11.3 — register the verified instance

[Issue #84](https://github.com/Mapped-Assembly/FormaRust/issues/84) adds a
single-fixture registry to the native interactive process. Run this after
P11.2 with its complete output directory.

```sh
python scripts/register-locator.py target/release/forma-service /tmp/locator-load /tmp/locator-registration
```

The trusted host checks the protocol, order and session hashes, re-scores
both traces and requires successful verification, replay and negative controls.
It supplies a certificate at startup via `--tool-certificate`. The certificate
pins the report digest, end revision, scene, epoch, configuration, bed and stop
identities, assembly poses, support pairs, operation and limits. Only the host
should supply this file. It is an input to the simulator, not a signed
attestation. Ordinary interactive sessions and the stateless
`plan-production` command have no authority to issue reservations.

The harness replays the assembled trial and compares every native response
before requesting registration in that same process. Each `tooling` command
carries an action, epoch and expected runtime revision.

- `register` requires the verification digest at the exact verified endpoint.
  The verification rig holds the initial lease while the cable is loaded.
- `release` requires the current lease and the measured TCP within 2 mm
  per axis of its parked position, where the test cable goes slack.
- `plan` takes a normal production order and an exact limits object. For a
  compatible free instance the registry adds one tool and its operation to
  a temporary catalog. The caller cannot supply that tool in stock or
  manufacture it as a projected output.
- `reserve` plans and locks the first operation in one serialized request.
  The service returns a fresh lease token only if the planner selected this
  fixture for the first batch. Subsequent motion and waits require the token.
  Projected inventory is never committed by reservation.
- `invalidate` retires the registration on a damage report. The service also
  checks native feedback at command boundaries. Missing parts, changed
  identities, lost deck support, excessive shift or tilt, or unavailable
  observations retire the tool. Restoring a pose cannot revive the lease.

The inspection envelope allows the 0.75 mm pocket clearance plus the 0.5 mm
initial seating tolerance, 0.5° rotation and at least 0.1 N deck support per
key. Compatibility is conservative and requires the same blank, direction,
load protocol, dwell and tolerances. Damage invisible to these measurements
requires an explicit report.

The [recorded check](../evidence/golden-epic/locator/registration.json)
includes the parked contacts, planner proposal, rejected requests and final
invalidation. No live token is saved. The verification blank remains on the
land. The demonstration ends with a simulated damage report and exits.
Physical production and inspection between two cycles belong to #85.

## P11.4 — align two distinct spacers

[Issue #85](https://github.com/Mapped-Assembly/FormaRust/issues/85) treats
alignment as a functional production operation. Two free 20 g spacers must
each move at least 1 mm toward +X, stay within the P11.2 tolerances throughout
the 0.6 s hold and retain alignment on the land after release. The idle
spacer must move at most 0.1 mm during each hold with its cable slack.
Both products are checked again after the second release. The inputs are
preloaded and the output is a pair of positioned spacers. This example
does not cut, reshape, feed or eject stock.

The [batch definition](../fixtures/production/locator/batch.json) lengthens
the bed and both stops. A center coupon serves only for verification. Two
production blanks occupy separate positions at ±34 mm along the bed. Each
has an ideal spring cable with a fixed return guide. Moving the gantry toward
one endpoint tensions only the selected line. The scorer uses the measured
endpoints and the complete routed length to calculate +X force. It checks
the selected face against the actual loaded stop and requires simultaneous
land and key support.

The [first design](../evidence/golden-epic/locator/batch/rejected-design.json)
passed center verification but the first off-center pull rotated the stop
0.547° against the 0.5° limit. Native inspection retired the lease before
the hold. The revised 22 mm keys, 28 mm jaws and 0.45 mm clearance per side
keep the 40 mm gap. The [fresh verification](../evidence/golden-epic/locator/batch/verification.json)
includes a physical missing-stop control. Stop masses remain model inputs.

The planner receives two blanks and a goal of two aligned pieces. The
registry supplies the operation and one compatible fixture. The host binds
the selected operation to the next unused body in ID order and scores the
native observations independently of the planned inventory. It parks the
gantry, inspects and releases the fixture, reconciles stock and replans.
The [batch report](../evidence/golden-epic/locator/batch/batch.json) records
the original and released poses through measured offsets, body digests,
fixture drift, contact ranges and shared configuration identity.

Run with the P11.2 environment and fresh directories.

```sh
binary=target/release/forma-service
python scripts/verify-locator.py "$binary" /tmp/spacers/verification --batch fixtures/production/locator/batch.json
python scripts/produce-spacers.py "$binary" /tmp/spacers/verification /tmp/spacers/batch
python scripts/produce-spacers.py "$binary" /tmp/spacers/verification /tmp/spacers/repeat --compare-trace /tmp/spacers/batch/production.json.gz
```

Each run replays assembly and verification into a fresh process. Both
production cycles continue in that process without resetting the solver.
The repeat compares downstream commands and results with lease tokens
removed. CI retains the packages and traces in `golden-epic-spacer-batch`.
The matched production removal and restoration comparison belongs to #86.
