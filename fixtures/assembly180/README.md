# Oblique shaft acceptance case

Open `shaft.forma.json` in standalone Studio Workbench. Two grounded annular
bearings have 4 mm bores (radius), 8 mm outer radius and 6 mm thickness.
Their centres are at stations −20 mm and +20 mm along the unit vector
(0.48, 0.36, 0.80). The 60 mm shaft of radius 3.5 mm starts vertical and
off axis. Two concentric mates and an axial plane leave only shaft spin free.

The expected rank is 5. Maximum absolute residual components must be at
most 1e-6 mm and 1e-8 in the solver's angular rows (direction differences,
dot products or radians depending on the relation). The shaft centre
starts the solved sequence at the origin. Changing axial-stop from 20 to
22 mm moves it to (0.96, 0.72, 1.60) mm with the bearings stationary.
Independent STEP checks use 1e-5 mm centre tolerance and 1e-7 relative
volume tolerance.

## Graph transaction

Send the final feature's grounded and constraints arrays to Design::edit
with op set to solve and id set to 11. This adds or replaces only the terminal
assembly. Use the current revision for preview and acceptance. Existing
component definitions are rebuilt locally. A failed solve leaves history
and revision unchanged. Optional source keys must be unique within a graph
and use 1–64 ASCII letters, digits, periods, underscores or hyphens.
Solver mates use one-based indices. Failure messages name constraints
above tolerance at the last iterate, which can include several contributors.
They do not establish a minimal conflicting subset.

Run from the repository root with the Studio build and test dependencies
used by the offline STEP assembly workflow.

```sh
cargo test --locked -p forma-core --lib -- assembly180 closed_loop
FORMA_WORKBENCH=1 bash scripts/build-studio.sh target/studio.html
python scripts/verify-kernel.py target/studio.html target/step179
```

The native test also reverses ground and mate order, compares pinned
frames, rejects contradictory axial stops and retries from the last good
revision. The browser result is recorded under shaft180 in results.json.
These checks cover static placement only.

## Branching carriage

Open `fork.forma.json`. The grounded base supports a prismatic carriage
and each arm pivots independently on that carriage. In the Workbench
assembly inspector, expand a joint to toggle **Limit travel** or **Drive
joint**. Clearing all three drives leaves three degrees of freedom.
Each rebuild starts from the component poses stored in the document.

The optional `limits` pair is inclusive and ordered. A single `drive`
sets the target. Prismatic travel is the signed projection of point B
minus point A along axis A in mm. Revolute travel is the right-handed
angle about axis A in degrees from the A reference tangent to the B
reference tangent. Each local tangent is projected local X, or local Y
when the absolute X component of the unit axis is at least 0.9. Angles
use a single interval within −180° to 180°. The endpoints describe the
same orientation. Multi-turn and wrapped intervals are unsupported.
Out-of-range drives fail before iteration. An undriven limit contributes
a residual only outside the interval. At a stop motion back into range
remains possible. Equal bounds lock the coordinate.

| Lift (mm) | Left (°) | Right (°) | Expected rank | DOF |
| --- | --- | --- | --- | --- |
| 8 | −30 | 45 | 18 | 0 |
| 4 | −60 | −30 | 18 | 0 |
| 12 | 30 | 60 | 18 | 0 |
| Free | Free | Free | 15 | 3 |

At lift h, the base and carriage centres are (0, 0, 1) and (0, 0, h+1).
Each arm centre is (s(15+6 cos θ), s6 sin θ, h+4), with s = −1 on the
left and +1 on the right. Use the commands and residual tolerances above.
The browser checks all four STEP centres to 1e-5 mm at each driven pose
and compares STEP bytes after a rejected 13 mm lift. See fork180 in
results.json. Native checks also reverse mate order, test recovery at
both stops and exercise a hinge about world X.

A mate marked `redundant` adds no independent equality rows at this pose.
The solver considers joints first, then other relations, sorting each
group by source key (unnamed first, input order breaks ties). The extra
parallel guide is implied by the carriage and left hinge. A redundant
mate may still restrict travel or matter at another pose. Every mate
remains in the solve. Rank and redundancy are local, first-order tests.

## Stable references and recovery

Open `interface.forma.json` in Studio. Each constraint binds body IDs
`a` and `b` to optional `ref_a` and `ref_b` selectors. The inspector
offers the same selectors. Point offsets `p` and `q` and directions
`u` and `v` stay in the authored document. The solver resolves them on
a temporary graph after every rebuild, before any iterations.

| Selector | Point origin and coordinate frame |
| --- | --- |
| center (default) | Original bounding centre and body frame, as in earlier documents |
| datum | Exact sectional solid origin and axes |
| start / end | Outer rim centre on the low / high cap of a rectangular or circular extrusion |
| bore | Midpoint of the unique circular through-hole axis |
| shaft | Midpoint of the circular outer cylinder axis |

Cap and cylinder references use the exact section axes, including positive
Z for **both** caps. Reverse the direction explicitly when needed. These
references require one layer and one outer loop. The cap origin can lie
inside a hole. The selector identifies a geometric role within a body,
without tracking a particular cutter across replacements. A missing or
ambiguous role is an error. General trimmed faces and individual choices
among several bores are outside this fixture.

| Operation | Expected pin centre (mm) |
| --- | --- |
| Load the fixture | (3, 2, 5) |
| Move circle 3 to X = −4 | (−4, 2, 5) |
| Increase extrusion 2 to 12 mm | (−4, 2, 9) |
| Save, reopen, reject conflicting base stop | (−4, 2, 9) |
| Retry with circle 3 at X = 1 | (1, 2, 9) |

Use the commands above. The browser compares both STEP solids and checks
the pin volume and centre (relative 1e-7 and absolute 1e-5 mm respectively).
See interface180 in results.json. Native tests additionally cover a
rotated datum, failed upstream resize, graph repair, undo/redo, broken
and ambiguous bores, and retry from the accepted revision.

On non-convergence, the solver retries subsets from the original seed
without rebuilding geometry. An isolated conflict means that the subset
failed and each single deletion converged from this seed. This local
diagnostic does not establish global infeasibility. Isolation allows 24
probes with at most 24 mates and four moving bodies per probe. On budget
exhaustion the message explicitly falls back to above-tolerance rows.
A single failing mate is reported separately. Accepted component nodes
survive failures. Subsequent document edits rebuild geometry locally.

## Driven joint motion

Load `fork.forma.json` in standalone Studio and select the assembly.
**Joint MJCF ↓** exports the committed pose. **Test joint travel** runs
MuJoCo 4.1.0 locally, without changing the document or the STEP export.
The existing **Simulate** inspection mode still moves the assembly as a
rigid unit.

The box motion path accepts one grounded root and a directed tree of
rectangular extrusions. Each moving body needs one parent, a drive and a
positive travel interval. Parallel guides are accepted only when all
hinges preserve the guide direction. For this path, other mates and
non-box solids are rejected. Every joint uses the solver's resolved child
anchor and axis, with the solved configuration as its reference pose.
The XML uses metres, radians and seconds. Set controls to the exported
joint references to hold the initial pose.

This test isolates joint behaviour in zero gravity. MuJoCo computes
inertias from exact boxes and material densities (default aluminium).
Position servos use illustrative gains. Contact is enabled even between
parents and children. This checks the specified simultaneous stroke,
without certifying all possible motions, loads or actuator performance.

| Check | Acceptance |
| --- | --- |
| Sample interval | 0.5 ms for 1,200 steps toward each stop |
| Lower targets | 4 mm, −60°, −30° |
| Upper targets | 12 mm, 30°, 60° |
| Intermediate and final frame samples per leg | Steps 10, 50, 100, 200 and 1,200 |
| Every step | No contact, travel within 1e-6 mm or degrees of bounds |
| Final target error | At most 1e-5 mm or degrees |
| Sampled centre and rotation matrix | At most 1e-4 mm and 1e-6 per matrix entry |
| Negative control | Change lift minimum to 1 mm and require base contact |

Only actuator controls are written. Native verification deliberately
overcommands the controls to test saturation. Studio drives to the
endpoints. At each sample a fresh Rust solve at measured coordinates
checks interference and supplies independent body frames. The browser
also compares the initial pose and checks STEP byte preservation.

```sh
python -m pip install mujoco==4.1.0
python scripts/html/verify_joint_motion.py target/joints
```

See `target/joints/joint-motion.json` and `fork.xml` for native results.
The offline browser commands above record `motion180` and `fork.xml`.
The shared execution workflow also runs this check under cad-roundtrip.

To compare the two runs directly, add
`--browser target/step179/results.json` to the native verification command.
The check matches sample ticks, compares each measured coordinate within
1e-9 m or rad and requires the same first contact step.

## Planar closed four-bar

Choose **Four-bar** in Studio or load `four-bar.forma.json`. The demo and
native test share the same document. **Test joint travel** actuates the
crank alone. Clear **Drive joint** and apply to check the single free
degree of freedom. The dynamic export requires the drive to be enabled.

The supported graph contains one grounded link, two ground-to-arm pins,
and a pin from each arm to the common coupler. The four axes must be
parallel. Only the input pin has a target and travel interval. Mate order
is immaterial. Other loops, passive joint stops and additional drives
are outside this check. Older documents with a separate angle constraint
still solve statically.

Three MuJoCo hinges form a tree. A connect equality joins independently
positioned rocker and coupler sites at the fourth pin. The aligned hinges
preserve planar orientation. The four meshes retain the rounded ends and
drilled holes. Mass properties come from the solved mesh in each local
link frame. Inspection and joint motion use the nearest explicit material
on the link's feature chain. A fillet inherits its input solid's material,
and a Boolean inherits its left operand's material. New stock defaults to
aluminium. Saving preserves the original assignments, so changing the stock
also updates any descendants that still inherit its material.

Contact uses MuJoCo convex hulls, so the pin holes do not provide contact clearance.
These are ideal pivots in zero gravity, without physical pin hardware.

Use the same native and browser commands above. The 52° initial pose
travels to 35° and then 103° using RK4, 1,200 steps of 0.5 ms per leg.
Check the following conditions.

- Check the site gap at every step against 0.001 mm and require zero contacts.
- Apply the box test's joint and pose tolerances at the same sample ticks.
  Solve all four CAD mates at the measured crank angle. Independently
  check the coupler centre against (36 cos θ, 36 sin θ, 19) mm.
- Disable just the closing equality on fresh native data. Require more
  than 1 mm separation after 100 steps toward 35°.
- Compare native and browser crank angle samples within 1e-9 rad.
  Confirm the browser STEP export is unchanged by the test.

Results appear under `four_bar` in joint-motion.json and `four_bar180`
in the browser results. Both runs also export four-bar.xml.

## Continuous guided placement

The housing replay in `scripts/verify-guided-placement.py` uses the recorded
source and feature answers from `evidence/guided-constraints`. On proposal
three it sends both rotation fields. Expect a rejection, unchanged base
and lid STEP files and another request for the panel. Retry with −10.25°
about +X. The 40 × 50 panel has a 20 × 25 opening, so contact must be
1,500 mm² within 1e−6 mm². Local X must be (0, cos θ, sin θ) within
1e−12. Restore after each answer and compare assembly STEP and MJCF
byte for byte with native replay. No inference server is required.

The same offline harness compares manual loads and `solve` proposals from
the same displaced, pitched two-body seed. Require identical scenes and
the residual tolerances above. Expect 3 DOF for coincidence or plane,
5 for distance, perpendicularity or angle, 4 for parallelism, 2 for
concentricity, 1 for revolute or prismatic and 0 for fixed.

Native fixtures in `guided::cad::constraints` also check the following.

| Case | Expected result |
| --- | --- |
| 31.25° block with a −23.75° side lug | Composed frame within 1e−12, 1,100 and 96 mm² contact within 1e−6 mm² |
| 27.345° wall with two undriven child mates | Same axis within 1e−8 in both support orders, 100 mm² wall patch within 1e−4 mm² |
| Posts on both axes | Reject all four cardinal turns and 5°, accept the free bar at 45° |
| Two opposing roll requests | Reject without changing the prior STEP, then satisfy the secondary 14.5° drive |

For the interface fixture the browser moves the pin's initial X offset
with a real pointer drag before editing the upstream bore. The stored seed
must change and the resolved centre must remain (3, 2, 5) mm within 1e−5 mm.
The shaft should retain one spin degree of freedom.

Run in a clean environment with Rust, the wasm32 target, wasm-bindgen,
Node, Python and Playwright Chromium. Run the comparison reader only in
the test environment with cadquery-ocp. Use fresh output directories.

```sh
cargo test --locked -p forma-core --lib -- assembly180 closed_loop guided::cad::constraints
cargo run --locked -p forma-core --example sheet_exchange -- target/step-native
FORMA_WORKBENCH=1 bash scripts/build-studio.sh target/studio.html
python scripts/verify-guided-placement.py target/guided
python scripts/verify-clean-step.py target/studio.html target/step-native target/step-clean
npm ci --prefix scripts/portability
node scripts/verify-workbench-drag.mjs
# With the independent reader and MuJoCo 4.1.0
python scripts/verify-guided-placement.py target/guided --reference
python scripts/verify-kernel.py target/studio.html target/audit
# With MuJoCo 4.1.0
python scripts/html/verify_joint_motion.py target/joints --browser target/audit/results.json
```

## Criterion audit for #180

Run against the #316 merge (`a562f139`) plus the guided placement change.
The checks above use recorded proposals, native Rust, standalone Chromium
158.0.8127.0 and MuJoCo 4.1.0. All 22 focused Rust tests passed.
The offline assembly run recorded zero network attempts and page errors.

| # | Result on the pinned cases | Evidence and limits |
| --- | --- | --- |
| 1 | Pass for supported references and shared constraints | Workbench checks the ten relation kinds, grounded frames, limit handling, reference rebinding and the same revision-checked solve for manual and proposed graphs. Guided face proposals lower to the same Rust revolute rows, with each accepted support grounded. The guided prompt exposes face placement, not the entire Workbench vocabulary. Stable roles cover datums, local offsets, caps and unique bores or shafts. Ambiguous interfaces fail. |
| 2 | Pass for continuous fitting and diagnostics | The two undriven child mates found 27.345° with either support order. The fork identified the redundant guide and recovered three free coordinates. The inconsistent pin isolated shoulder and base-stop at 2 mm residual, excluding pin-guide. Failed edits retained the previous STEP. Conflict isolation is local and bounded. Workbench reports rank and per-mate residuals. Guided placement returns the pose and contact areas, with support IDs on fit failure. |
| 3 | Pass for all three mechanisms | The shaft retained rank 5 and one DOF at 20 and 22 mm, with maximum translation error below 2.49e−14 mm. The fork solved three driven poses with residuals below 5.37e−11 mm and 2.14e−9 in angular rows. Four-bar closure held at 52°, 35°, 74° and 103°. Releasing the drive restored one DOF. Native cases reversed input order from fixed initial poses. |
| 4 | Pass for drag, recovery and sampled motion | Drag changed the authored pin X from 1 to 6 mm. The solved centre remained (3, 2, 5) mm. Moving the bore and thickening the plate gave (−4, 2, 9) mm. Save, reload, conflict, rollback and retry ended at (1, 2, 9) mm. The guided retry preserved the first two solids. Both legacy process tests passed, including unchanged file times and no prior model dispatch. Replay revalidates the journal and Workbench can rebuild geometry. The motion checks sample driven trajectories and exercise deliberate interference. |
| 5 | Pass for the driven tree and planar loop | Both engines ran 2,400 steps per mechanism with ten sampled poses each. Fork position error was below 5.29e−8 mm, slide disagreement was zero and hinge disagreement below 1.12e−16 rad. Both detected obstruction at step 122. Peak pin gap was below 7.11e−6 mm. Disabling closure opened the pin 5.2865 mm. Crank disagreement was below 4.45e−16 rad. Travel preserved STEP bytes. The guided inspection spin is separate from these joint tests. |

The rotated housing reproduced identical STEP and MJCF in native replay.
The independent STEP reader found one valid 6,000 mm³ solid centred at
(102, 40, 30) mm for the panel. MuJoCo read local X as approximately
(0, 0.98404070, −0.17794355). The clean Python environment excluded the
comparison packages. The local host itself has system OCCT installed.
The STEP workflow checks its absence on a fresh runner before building,
then runs the reader and motion comparison separately. Require that job
to pass before closure. These fixtures do not establish global clearance,
arbitrary trimmed face naming or dynamics for unrestricted joint graphs.
