# FormaRust 0.3.0

FormaRust now owns CAD authoring, assembly, publication and simulation in
the standalone workspace. The Linux and Windows packages no longer require
OpenForma, OpenCAD, CadQuery or OCCT. The workspace starts empty and leaves
machine execution under user control.

## What you can do

- [Author and revise an asset](asset-publication.md) with immutable versions,
  provenance and rollback. Reopen the editable tree after a restart.
- [Build an assembly](guided.md) with continuous 3D placement, retry a failed
  component and resize the saved machine without calling the model again.
- [Edit CAD](workbench.md) with curved surfaces, blends and assembly constraints.
  [Inspect supported STEP parts and assemblies](../fixtures/step179/README.md)
  with units, placements and mass properties.
- [Move between native execution and offline Studio](studio.md) with the
  shared Rust kernel and MuJoCo 4.1.0. Keep the source document for edits.
- [Generate mechanisms](cad-migration.md#mechanism-and-hardware-generators)
  using the source-built solid worker. The gear motion is prescribed, the
  hinge clearance check is sampled, and the flexure uses a linear beam model.

## Upgrade from 0.2.0

Back up the project and its asset store together. Keep the previous bundle
and immutable pins until the new workspace has reopened the project.
[Follow the migration and rollback guide](workspace-launcher.md#authoring-and-migration).
Protocol 1 and the existing versioned scene formats retain their own identifiers.
The client and Rust packages move to 0.3.0 together.

The [#175 audit](https://github.com/Mapped-Assembly/FormaRust/issues/175)
covers 64 contracts. Of these, 60 are exact within their documented profiles,
two are display approximations and two legacy interfaces are retired.
Save STEP and editable sources before moving projects that rely on live
kernel objects or Python model scripts. Read the [supported profiles and
recovery paths](cad-migration.md) before converting historical assets.

## Release packaging

After merging to main, run [Standalone workspace acceptance](../.github/workflows/release-wheel.yml)
on the release commit. Use the two release artifacts from the same successful
run. Each contains the archive that passed installation and its SHA-256
manifest. The Linux artifact also contains the platform-independent client.

| Artifact | Files for the v0.3.0 release |
| --- | --- |
| release-linux-x86_64 | forma-workspace-linux-x86_64.tar.gz, workspace.json, forma_rust_client-0.3.0-py3-none-any.whl |
| release-windows-x86_64 | forma-workspace-windows-x86_64.tar.gz, workspace-windows-x86_64.json |

Publish the five files individually with their original names. Confirm both
manifest URLs and checksums before distributing the wheel. Keep older
release links intact. [Build and test instructions](unified-release.md).
