# Unified OpenForma release

OpenForma owns public workspace distribution. Its release workflow checks out an
exact FormaRust and OI revision, builds the public OpenForma wheel, then passes
`--openforma-wheel PATH --openforma-version VERSION` to this packager alongside
`--workspace-openforma-revision COMMIT`.

The wheel's name/version are validated before packaging. A temporary client build
pins its adapter to that exact version; the source checkout and legacy demo pins
are unchanged. The resulting bundle records the wheel checksum and undergoes native
asset, installed CLI/MCP and browser persistence acceptance before publication.

The OpenForma release contains the archive and workspace.json. Python publication
depends on those assets being available. No FormaRust release/tag or npm publication
is needed. This repository's distribution workflow remains a standalone regression
check and does not publish releases.
