# Fixtures

`table.forma.json` reproduces the existing lab-workbench input from OI's
`scripts/smoke.mjs`: a tabletop and cabinet base expressed as Form mechanical
placement envelopes in Z-up millimeters. This is illustrative approximate geometry,
not fabrication-ready CAD.

`room-table.oi.json` was produced using the real OI `importForm`, `makeManifest`
(with bundling enabled), and `readManifest` at commit
`03c835ea0e5537bc172e2603431b5b0b802d7281`.

Reproduction from that OI checkout with dependencies installed:

1. Read `table.forma.json`; hash `JSON.stringify(input)` with SHA-256.
2. Call `importForm(input, 'lab-workbench.json', digest)`.
3. Create a workspace with room `[6,5,3]`, one visible instance `table-01` named
   `Lab workbench`, position `[2,0,1]`, rotation `[0,30,0]`, and the imported asset.
   Use animation `{duration:3, loop:true, tracks:[]}`.
4. Call `makeManifest(workspace, true)` and validate with `readManifest`.
5. Serialize with two-space indentation.

`coordinate-golden.json` was independently evaluated using Three.js:
`new Vector3(...point).applyMatrix4(new Matrix4().makeRotationX(-Math.PI/2)).multiplyScalar(.001)`.
Inputs include nonzero coordinates on all axes and negative coordinates. The Rust
tests compare against these values with numeric tolerance, then check the inverse.
No browser, CAD service or external repository is needed to run the Rust tests.

`edit-commands.json` is the deterministic move/create/resize/undo/redo sequence.
`parent-frame-golden.json` uses nonzero XYZ rotations for both a table and its
child zone. Its world point was computed independently using Three.js at the OI
revision above: compose each translation/quaternion/unit-scale matrix from an
XYZ Euler, then apply the child matrix followed by the parent matrix to the point.

[Aegis 11](aegis363/README.md) freezes the #363 arm and torso crossings, including the source motion and analytic sweep control.
