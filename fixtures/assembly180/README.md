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
