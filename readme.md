# FormaRust

Shared Rust scene-editing core for OpenIndustries and OpenForma. This first slice
implements validated contracts, an OI importer, and authoritative scene edits;
it does **not** implement CAD, physics, an HTTP server, or OI UI integration yet.

## Run

Install a stable Rust toolchain with Cargo, rustfmt and Clippy, then:

```bash
cargo test --workspace --locked
cargo run --locked -p forma-service -- import-oi room-table < fixtures/room-table.oi.json > /tmp/forma-scene.json
cargo run --locked -p forma-service -- validate < /tmp/forma-scene.json
cargo run --locked -p forma-core --example edit_scene > /tmp/edited-scene.json
```

The CLI reads JSON on stdin, writes a validated snapshot on stdout, and exits
nonzero with an error on stderr for invalid/unsupported inputs. The service crate
is the process boundary for the later HTTP service; it is not a running server.

The editing example moves the table, creates/resizes a parent-relative work zone,
then undoes and redoes the resize. Receipts go to stderr and the final revision-5
snapshot goes to stdout. See [edit commands](docs/editing.md) for retry/history rules.

## Boundaries

- `forma-core`: serializable identities, asset references, instances, rectangular
  planning regions, stable selection targets, validation, source adaptation.
- `forma-service`: minimal executable consuming only the public core API.
- `fixtures`: an actual OI-produced portable room/table scene and coordinate goldens.
- [Contract mapping](docs/contracts.md): units, versions, ownership and unsupported data.
- [Fixture provenance](fixtures/README.md): source revisions and reproduction.

The Rust snapshot owns current placement and region data. Its source archive is
provenance, not a second editable scene. Geometry stays in OpenForma;
rendering/picking stays in OI. No physical changes are inferred from planning regions.

Roadmap: [MVP epic #1](https://github.com/Mapped-Assembly/FormaRust/issues/1).
