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
