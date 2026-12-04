# FormaRust

Shared Rust scene-editing core for OpenIndustries and OpenForma. This first slice
implements validated contracts and an OI importer; it does **not** implement CAD,
physics, edit commands, an HTTP server, or the OI UI integration yet.

## Run

Install a stable Rust toolchain with Cargo, rustfmt and Clippy, then:

```bash
cargo test --workspace --locked
cargo run --locked -p forma-service -- import-oi room-table < fixtures/room-table.oi.json > /tmp/forma-scene.json
cargo run --locked -p forma-service -- validate < /tmp/forma-scene.json
```

The CLI reads JSON on stdin, writes a validated snapshot on stdout, and exits
nonzero with an error on stderr for invalid/unsupported inputs. The service crate
is the process boundary for the later HTTP service; it is not a running server.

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
