# Winch assembly binding · #433 M1

Run `cargo test --locked -p forma-core --test assembly_graph`. The [fixture](../../crates/forma-core/tests/winch/assembly.json) pairs a native Scene with an assembly declaration. It uses synthetic box assets, opaque test digests and a rope represented by a linear connection. No motion, heat, current or trip is authored.

Call `forma_core::assembly_graph::compile(&scene, study_json)` or `compileAssembly(sceneJson, studyJson)` in WASM. The latter returns JSON text. This is a spatial and connectivity pass for the shared study machinery. It neither grants an execution capability nor implements a second simulator. M0 runtime checks stay red.

## Inputs

- Bind the entire scene by ID and revision. Part IDs are instance IDs. Asset version resolution and source digest comparison precede port binding. Use ASCII letters, digits, underscores and hyphens for local names. Model keys identify component families for later solver binding. They are opaque here, not evidence of solver support.
- Use m or mm throughout the declaration. Scene coordinates stay in meters. Pin offsets are relative to asset centers. Wire waypoints are in the scene frame. Positive and return conductors carry V, signal ports carry dimensionless values, thermal ports use K, shafts rad/s and linear ports m/s. Each directed pair requires one output and one compatible input. Direction denotes port ownership, not a ban on reverse power. Use distinct terminals for branching.
- Electrical and signal limits are [V, A]. Output maxima must fit both receiver and conductor ratings. Each pair has either a routed wire or a detachable plug. A plug closes within 1 µm of coincidence. Moving a connector means editing the authoritative scene and rebinding its revision. A separated plug is valid. Missing pins and unbound terminals are errors.
- Geometry support covers unrotated root solids, common positive shaft axes with coincident mount points, and collinear translation along a declared axis. Travel is a signed displacement from the initial pose. Check the entire conservative swept box against the other parts. Wire segments use radius-expanded boxes for all parts except their two owners. Require polyline length plus minimum slack to fit the cut length. Moving wired endpoints, nested frames and rotated placements are rejected. No mesh, bend radius, wire-to-wire, mating key or bolt pattern certification is implied.

## Output

Sorted maps preserve component and link IDs. The schematic includes disconnected edges. The netlist contains only engaged electrical and signal pairs. Harness entries give actual route lengths, normalized cut specifications and endpoints. The BOM links components to source revisions and one line per cut wire. Mechanical and thermal adjacency and the pin table share the same endpoint keys. Reconstruct connectivity from these maps on each edit. Never infer measured behavior from connectivity alone.
