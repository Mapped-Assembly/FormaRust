# Author OpenForma primitives with FormaRust

The optional `forma-solid` executable translates one OpenForma
`forma.solid-asset/1` declaration to a workbench feature tree. The shared
Rust kernel evaluates the tree and emits STEP. For [native asset publication](asset-publication.md#native-authoring), the Rust service calls the same kernel directly and owns identity, versioning and verification. The standalone worker remains available to external adapters.

## Local build and smoke test

Run from the FormaRust repository. This binary requires a separate build
during migration. Add its directory to the OpenForma worker's PATH.

```sh
cargo build --locked -p forma-core --bin forma-solid
cargo test --locked -p forma-core --test solid_asset
export PATH="$PWD/target/debug:$PATH"
stage="$(mktemp -d)"
(
  cd "$stage" || exit 1
  forma-solid <<'JSON'
{
  "schema_id": "forma.solid-asset/1",
  "operations": [
    {"shape":"box","size":{"x_mm":100,"y_mm":60,"z_mm":12},"center":{"z_mm":6}},
    {"shape":"cylinder","operation":"cut","size":{"x_mm":10,"y_mm":10,"z_mm":14},"center":{"x_mm":-25,"z_mm":6}},
    {"shape":"box","operation":"cut","size":{"x_mm":20,"y_mm":16,"z_mm":6},"center":{"x_mm":20,"z_mm":11}}
  ]
}
JSON
)
```

Expect one solid with a 10 mm through-hole and 4 mm blind pocket. The
analytic volume in cubic millimetres is `72000 - 300π - 1280`. Lowering the
last tool's Z centre to 10 mm removes another 320 cubic millimetres.

## Worker contract

Use a fresh staging directory and a single stdin JSON document (64 KiB
maximum). A successful exit prints a `forma.solid-result/1` receipt with
kernel version, analytic volume, solid count and axis-aligned bounds in mm.
The output files are `model.step` (analytic geometry), `model.stl` (binary
display preview) and `model.tree.json` (a replayable workbench `load`
transaction). Send the tree to `Design::edit` to reopen the model.
On failure the diagnostic goes to stderr. Discard the entire staging
directory, including any partial writes following an I/O error.

This path accepts centred boxes and Z-axis cylinders, followed by additions
or cuts in declaration order. Cylinder diameters must agree. Up to 128
operations expand to at most 383 nodes. Kernel tolerances, preview precision and topology limits can
reject smaller programs. There is no automatic fallback to a legacy kernel.
For one standalone added box, set `axis_labels` to true to cut polygonal
X, Y and Z outlines into its positive faces. Letter size is 45% of the
shorter face side. Depth is 5% of the smallest box dimension up to 0.5 mm.
The worker checks each removed volume and rereads the oriented planar STEP
shell for closure, bounds and volume. Use the tree to reopen the model.
The general sectional STEP importer requires a common prism axis and
cannot reconstruct this three-axis engraving.

Use [features mode](cad-migration.md#editable-features) for editable sketch,
edge, pattern and mirror operations. STEP validation covers export topology. It does not
replace an independent STEP reader or certify an STL for fabrication.

See the [production CAD migration audit](cad-migration.md) for the installed adapter boundary, operation coverage and executable checks.
