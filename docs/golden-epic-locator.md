# Golden Epic P11.1 — assemble a twin-stop locator

[Issue #82](https://github.com/Mapped-Assembly/FormaRust/issues/82) covers
assembly in simulation. The resulting fixture is **unverified** and unavailable
to the production planner as a tool. Load testing belongs to #83.

The [inventory-fed forming experiment](inventory-spacer-cell.md) covers physical feed,
permanent compression, gauging, ejection and jam recovery in a separate cell.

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

Use the native Linux build and MuJoCo 4.1.0 library setup in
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
python scripts/check-locator-evidence.py target/release/forma-service /tmp/locator-load
```

The [verification record](../evidence/golden-epic/locator/verification.json)
includes the assembled instance, limits, observed ranges, violations and
replay results. CI retains both pinned packages, resolved orders, reports and
compressed command traces in `golden-epic-locator-load` for 14 days.
Session hashes cover the uncompressed JSON bytes. Registration is a separate
step, described below.

### #124 P3 — Rust assembly evidence

The [Rust observer](../crates/forma-core/src/locator.rs) reads the compiled
order, batch dimensions and load limits. Run the commands above to reproduce
both arms. The controller changes one stock goal, leaving the spare stop on
the floor in the control. Both arms must use identical resolved orders and
one configuration digest. Each arm starts with loose stock and runs continuously
through the pull. Native replay starts a fresh process from the same inputs,
compares every recorded response and obtains a verdict at the final revision.

The interactive service enables auditing at launch with `--verify-locator`.
It collects the native projections of completed actions before encoding the
response. The read-only request `{"op":"locator_evidence"}` accepts no
measurements or expected outcome. The observer retains the initial stock,
peak bilateral lifts and a rolling window of the last three actions. This
keeps its memory bounded even for long production sessions.

* `assembly_evidence` identifies each stop by measured socket position, checks
  its lift and validates release over the last 0.5 s of the settling wait.
  Every seated key must independently support its weight on the deck. The
  gripper must be clear, the stop still and the pose within the order limits.
  The report includes measured centers, maximum errors, minimum support and
  withdrawal, sample count, loose stock and the exact revision interval.
* The [load check](../crates/forma-core/src/locator/load.rs) uses the unloaded
  reference immediately before the commanded pull. Both trials are graded
  over the pull endpoint and following hold. The control must fail by measured
  excess X travel. The name of the trial is never supplied to the observer.
* A missing interval, stale revision, changed body or invalid measurement
  cannot qualify the fixture. The live test challenges each arm before the
  hold, at completion, with a forged result and after further motion. A separate
  replay removes an interior sample and must return inconclusive.
* The CI verification JSON records the tested revision, model digest, solver
  version and time step. Inspect the accompanying order, initial package and
  compressed sessions for model inputs, commands and all observations.
  The older checked-in P11 records predate this observer. Generate new
  evidence before registering a tool.

The P11 stock planner and inventory audit remain in use. Subsequent batch
spacers have separate return pulleys and their own production measurements.
This proof covers the locator with the reference preloaded blank only.

## P11.3 — register the verified instance

[Issue #84](https://github.com/Mapped-Assembly/FormaRust/issues/84) adds a
single-fixture registry to the native interactive process. Run this after
P11.2 with its complete output directory.

```sh
python scripts/register-locator.py target/release/forma-service /tmp/locator-load /tmp/locator-registration
```

The trusted host checks the protocol, order and session hashes, rebuilds
the fixture and requests fresh native scores for both traces. It requires
successful verification, replay and negative controls.
It supplies a certificate at startup via `--tool-certificate`. The certificate
pins the report digest, end revision, scene, epoch, configuration, bed and stop
identities, assembly poses, support pairs, operation and limits. Only the host
should supply this file. It is an input to the simulator, not a signed
attestation. Ordinary interactive sessions and the stateless
`plan-production` command have no authority to issue reservations.

The harness replays the assembled trial and compares every native response
before requesting registration in that same process. The registry also
requires a fresh passing Rust proof with both sockets occupied at the
registration revision. Each `tooling` command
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

## P11.5 — remove and restore the locating stops

[Issue #86](https://github.com/Mapped-Assembly/FormaRust/issues/86) asks
whether the fixed bed can align the two spacers on its own. In the
[matched simulation](../evidence/golden-epic/locator/batch/comparison.json)
the bed alone failed both pieces. Reinstalling the same stops restored
both passes.

| Condition | Conforming | Peak X error | Peak spacer angle | Measured X pull during hold |
| --- | ---: | ---: | ---: | ---: |
| Both stops seated | 2/2 | 1.776 mm | 0.089° | 0.564 N |
| Both stops on the floor | 0/2 | 26.379 mm | 33.0° | 0.073–0.097 N |
| Same stops reseated | 2/2 | 1.776 mm | 0.089° | 0.564 N |

Each arm starts a fresh native process and replays the same P11.4 package
through center verification. The gantry parks and releases cable tension.
For removal, it grasps each stop, lifts it at least 35 mm and returns it
to its original floor location. The restored arm performs the same removal
and then reinstalls both bodies in their original sockets. The scorer checks
component digests, measured support, positions and the starting stock.
The fixed bed, pockets, preloaded coupon, spacers, cable geometry, gantry
and physical limits remain in the scene. Setup times differ by intervention.

The comparison uses a fixed experimental program outside the production
registry. No planner, automatic replacement, retries or inference are
allowed. The model is deterministic. After settling, every arm gets the
same six production commands. Each spacer receives a pull, a 0.6 s hold
and a return to park. The second spacer is attempted even if the first
fails. The measured force depends on the spring extension. Excess travel
relaxes the cable, so this experiment matches actuator commands and does
not impose constant force.

The product verdict uses the same travel, support, height, angle, idle
motion and release checks in all arms. Jaw and deck engagement are reported
separately so a viable bed-only result can pass. A missing contact alone
cannot establish dependency. If geometry and support pass but the spring
load falls outside the envelope, the product result is inconclusive.
Both controls must demonstrate successful engagement. A passing bed-only
batch would change the verdict to `batch_succeeded_without_stops`.

These results support the removable pair's contribution for this model
and program. They do not establish that each stop is individually necessary,
exclude another alignment method or validate hardware.

### Reproduction

Use the P11.4 verification directory above with a fresh output path.

```sh
python scripts/compare-locator.py target/release/forma-service /tmp/spacers/verification /tmp/locator-comparison
```

Each arm saves its intervention and production trace, then replays the
entire sequence from the initial package and compares native receipts and
observations. The report includes SHA-256 digests of uncompressed traces.
CI retains the three reports and compressed traces in
`golden-epic-locator-comparison` and the common starting package in
`golden-epic-spacer-batch` for 14 days.

## #264 step 4 — transfer between spacer cycles

The [simulated handoff results](../evidence/golden-epic/locator/batch/handoff.json)
use the same verified locator, preloaded pair and physical scoring rules as
P11.5. Each row starts from an independent copy of the verification inputs.
The gantry removes and reinstalls the actual stops in the restored trial.

| Stops | Uninterrupted | Across hosts | Tick to Studio | Tick back to native | Final X errors A / B (mm) |
| --- | --- | --- | ---: | ---: | --- |
| Present | 2/2 | 2/2 | 27470 | 32474 | 1.450 / 1.450 |
| Removed | 0/2 | 0/2 | 47219 | 52223 | 26.668 / 26.613 |
| Restored | 2/2 | 2/2 | 64153 | 69157 | 1.450 / 1.450 |

The removed pair missed the 2.2 mm limit, lost support and failed the
height and angle checks. Both motion requests completed. The scorer permits
success without jaw contact. Each product's final X error matched its
uninterrupted measurement exactly.

### Protocol and limits

Native runs cycle A and writes a standard `.forma.zip` after releasing
the gantry. The blanks and stops may still be in contact. Offline Studio
opens the file paused through its live file picker. An immediate download
must preserve the entire run record. For the present arm, the test also
changes a solver word and recomputes the archive checksum. Native must
reject it and Studio must retain the original world after replacement fails.

The batch fixture pins each blank to a pull station in joint millimetres.
After reopening, Studio requests A again with the unused ID
`repull-spacer-A` at the current revision. The lifecycle ledger must reject
the retired input with `LOCATION` before dispatch. The test compares the
entire worker snapshot (including inventory and both receipt lists) and
the re-saved run record against their pre-request values. The present
trial also removes the first ledger event and recomputes the archive hash.
Native must reject that archive when replaying the completed moves.

Studio pulls, holds and releases B through the tool panel, then
rejects a conflicting request ID from A without advancing. A fresh native
process checks the returned vector, observes the world and advances one
tick. The comparison checks requests, receipts, measured poses and both
products against the uninterrupted runs. The report reads consumption from committed
transform events and matches both input digests and pull IDs against the
physical trace. A completed pull spends a blank even if inspection fails. Verification comes
from the independent fixture inputs. This simulation does not grant a
tool lease or allocate shared stock.

### Reproduce

Use the MuJoCo 4.1.0 environment in the [native action](../.github/actions/native-service/action.yml),
Node 22, Python 3.12 with Playwright and Chromium, the Rust wasm32-unknown-unknown
target and wasm-bindgen-cli 0.2.108.

```sh
set -eu
out=$(mktemp -d)
cargo build --locked --release -p forma-service --features mujoco
bash scripts/build-studio.sh "$out/studio.html"
binary=target/release/forma-service
python scripts/verify-locator.py "$binary" "$out/verified" --batch fixtures/production/locator/batch.json
python scripts/compare-locator.py "$binary" "$out/verified" "$out/control"
python scripts/spacer-handoff.py "$binary" "$out/studio.html" "$out/verified" "$out/control" "$out/handoff"
cat "$out/handoff/comparison.json"
```

The Locator tooling workflow publishes both boundary archives, compressed
events, the returned observation and next step, and scores for each
condition in `spacer-live-checkpoints`.
