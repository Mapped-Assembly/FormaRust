# Declarative initial fit

[Issue #363, M1](https://github.com/Mapped-Assembly/FormaRust/issues/363) adds an
optional `non_penetration` policy to native scene 0.3.0. `Scene::validate`
checks the current authored pose on every load, candidate edit and publication.
`Scene::compile_non_penetration` returns the same result with per-pair evidence.
An unguarded scene returns `None`. A guarded scene always reports
`path_verified: false`. The fit is specific to the supplied physical geometry
and pose. It grants no permission to move between samples.

## Try the mount

[The complete example](../fixtures/non-penetration/mount.json) places two
1 mm shells 3 mm apart along Z. The free space between them is 2 mm.

```sh
cargo run --locked -p forma-service -- check-fit < fixtures/non-penetration/mount.json
cargo test --locked -p forma-core --test non_penetration --test aegis363 --test trajectory
cargo test --locked -p forma-core --lib non_penetration
```

Change the plate's Z translation to `0.001` m. The initial fit now fails
with the rule ID, feature IDs, triangle offsets, witness points and effective
gap. Set the phase to `locked` to permit this exact seat/pad contact. Move
the plate closer and the policy still rejects the overlap.

## Binding and evidence

| Declaration | Meaning |
| --- | --- |
| `phase`, `phases` | Current state and unique state vocabulary. Every binding is checked, even while inactive. |
| `surfaces[]` | Stable surface and instance IDs, asset ID, source digest and matching filesystem and cloud pins where present. Visibility and display names have no effect. |
| `units`, `frame`, `local_frame` | Vertices use `mm` or `m` in `instance_y_up` or `cad_z_up`. Convert CAD XYZ to scene X,Z,−Y. Apply the optional Y-up attachment (metres and XYZ degrees, identity by default), instance pose and ancestor frames in order. |
| `geometry`, `features[]` | A `solid` is a connected, consistently wound, closed convex mesh. A `shell` needs positive `thickness_mm` and occupies the union of triangles expanded on all sides by half that value. Feature IDs are unique per surface. Each triangle has three XYZ vertices. |
| `rules[].a`, `rules[].b` | Each endpoint pins a `surface_id` and its full `revision`. A surface cannot pair with itself. Reversed declarations also conflict if their active phases intersect. |
| `required_gap_mm`, `active_phases`, `contacts` | A nonnegative free gap applies throughout the listed phases. Even at zero gap, touching requires an explicit `a_feature`, `b_feature`, `phase` entry. That interface alone may reach zero gap in the named phase. A contact never allows overlapping interiors. |
| `motion_model`, `response` | `rigid` uses a fixed mesh. `deforming` binds one supplied skin sample, which must be repinned after changes. The supported response is `block`. |

Generate each revision from its surface object using Rust `Surface::revision()`,
`forma-service surface-revision` on stdin, or the WASM export
`surface_revision(json)`. The pin covers the typed declaration, including
local placement, geometry, features and source identity. The compiler never
infers a new pin from changed input. Producers must supply complete physical
triangles and authenticate the source asset. A matching digest alone cannot
prove that arbitrary supplied triangles cover a CAD model.

The Rust editor accepts `set_non_penetration` with a complete `policy`
and `set_non_penetration_phase` with a `phase`. These use normal revision
guards, undo and redo. Invalid candidates leave the previous scene, revision
and edit history intact. Reparenting and refits resolve the current hierarchy
anew. Native snapshots carry the declarations. Portable OI replacement
cannot discard a guard. WASM exposes `Scene.non_penetration_report()` and
structured error details. After building the browser bindings, run
`node scripts/aegis363/check-fit.mjs` to exercise rejected edits and reload.

For the Workbench rectangular extrusion, pass
`"binding":{"instance_id":"left","surface_id":"left-solid"}` on
`instance_asset::prepare`'s `compile` request. Use the returned `surface`
and `selector`. The extrusion node ID names the full solid. Replacement
rebuilds only the selected instance's exact CAD binding from kernel vertices
before final validation. Custom attachments and feature maps require an
explicit new surface and selector pins in the publication precommit hook.
Publication cannot lower a gap, change phases or drop protections.

## Scope and failure modes

- `NON_PENETRATION` identifies a conflicting rule, both features and a
  witness in world millimetres. Points lie on the original triangles.
  Occupied gap subtracts shell radii. Solid interior overlap or containment
  reports a null gap because boundary distance is not penetration depth.
- `NON_PENETRATION_BINDING` rejects absent, conflicting or inconsistent
  declarations. `NON_PENETRATION_STALE` rejects a changed source, asset
  pin or surface revision. Schema and decoding errors use normal scene errors.
- `NON_PENETRATION_UNRESOLVED` rejects unsupported topology, poorly
  conditioned triangles and exhausted work. Limits per compilation are
  2 million vertex transforms, 12 million triangle pairs before pruning and
  250,000 triangle proximity queries. A shell supports up to 32,768 faces,
  a convex solid up to 128. The supported coordinate envelope is ±1,000 m.
  Shell thickness is 10⁻⁶ to 10⁶ mm. Free separations within 10⁻⁹ mm of
  contact are treated as touching. No negative gap is intentionally waived.
- The checker uses floating-point distances, convex separating axes and
  containment. It does not repair meshes, certify proxies or provide a swept
  clearance guarantee. Workbench interference checks and sampled trajectory
  previews retain their original evidence levels. Use [M2 sweep verification](non-penetration-sweeps.md)
  to check a motion segment. See [guarded runtime commits](non-penetration-runtime.md) for M3.

[The frozen Aegis tests](../fixtures/aegis363/README.md) feed the shared
compiler both pilots' complete shoulder/chest pairs at rest and all five
isolated crossings. Their 1 mm test shells and 2 mm free gap are regression
parameters. Translating the obstacle gives a control for binding and reload.
The [corrected suit](../fixtures/aegis363/GAIT.md) runs the full two-pilot gait separately.
