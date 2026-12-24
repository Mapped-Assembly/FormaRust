# FormaRust 0.2.0

This candidate extends native and browser execution with MuJoCo 4.1.0.
The embodied-agent examples now cover cross-machine probe reuse, native
handoffs and inspection decisions under different cost schedules. The
recorded scenarios demonstrate specific tasks, not arbitrary machine control.

The integrated distribution targets OpenForma 0.4.9 and OpenIndustries 0.3.1.
The workspace package version changes to 0.2.0. Protocol 1 and existing
scene schema identifiers are unchanged. The bundled Python client derives
its authoring requirement from the supplied OpenForma wheel.

Keep grouped snapshots from older workspaces. This build rejects `set_items`
and its WASM importer rejects grouped 0.4.0 snapshots containing `items`.
Save committed state before closing because undo history resets on reopen.
