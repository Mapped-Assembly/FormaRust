# Standalone workspace distribution

FormaRust owns the client wheel and platform archives. Build with Python 3.12,
MuJoCo 4.1.0, Node 22, stable Rust with wasm32-unknown-unknown and wasm-bindgen
0.2.108. The [build matrix](../.github/workflows/release-wheel.yml) includes
the native linker setup and pins the dashboard separately.

```sh
python scripts/package_demo.py --workspace --oi consumer --oi-revision "$(git -C consumer rev-parse HEAD)" --output dist/workspace.tar.gz
python scripts/installed-distribution-test.py dist/workspace.tar.gz
```

The second command checks the installed dependency set, archive, checksum rejection,
offline startup, #184 edit and rollback, MuJoCo execution, EcoIR and MCP. The
compatibility adapter is confined to a separate test feature and Python test
environment. Independent STEP readers are optional test tools.

CI does not publish releases. For an unpublished version use the extracted archive
or an explicit manifest. Before distributing a client version, publish matching
workspace.json and workspace-windows-x86_64.json under its FormaRust vVERSION
release. Each JSON record needs schema 1, protocol "1", python "3.12", platform
linux-x86_64 or windows-x86_64, the HTTPS archive URL in url and its SHA-256
in sha256. Keep prior pins immutable. See [migration and rollback](workspace-launcher.md).
