# World ownership and handoff

[Issue #264](https://github.com/Mapped-Assembly/FormaRust/issues/264) · Source inventory at
[ae68538](https://github.com/Mapped-Assembly/FormaRust/tree/ae68538b4a53680708e1556cbde62aa847ab1f94).
The contract below separates existing stores from the integration still required.
A scene snapshot describes a layout. It does not authorize execution or identify
the complete history of a production run.

## Current writers and recovery paths

| State | Writer and identity | Durable boundary |
| --- | --- | --- |
| Layout | [Editor](../crates/forma-core/src/edit.rs) accepts a scene ID, expected revision and command ID. Undo and redo advance the revision. Selection, camera and drag previews stay local. | [Store](../crates/forma-service/src/storage.rs) locks the native data directory, keeps its UUID in `workspace-id` and atomically replaces `<hex UTF-8 scene ID>.json`. The WASM editor returns snapshot bytes to its caller. Both now check the requested scene ID on reopen. Editor retry receipts and undo stacks are session-local. |
| Geometry | [Publication](../crates/forma-core/src/publication.rs) prepares a candidate against a base asset version and explicit instance IDs. The host verifies artifact bytes and dependencies before commit. | The asset root holds immutable manifests and geometry. The native store recovers `publication-intent.json` across scene, `jobs.json` and `publications.json` writes. [Scene packages](native-scene-packages.md) carry exact registered assets and attachments. |
| Motion | [Execution](../crates/forma-core/src/execution.rs) owns stepping, feedback and request receipts. Interactive dispatch checks epoch, expected runtime revision and request ID. The action ID selects a definition. | Live state belongs to the active runtime. Only supported explicit checkpoints can continue. A measured pose never edits an authored transform. |
| Material | [Ledger](../crates/forma-core/src/lifecycle.rs) applies an operation at a ledger revision and tick. Entity identity survives movement and remains reserved after retirement. | Replay the opening manifest and ordered events through Ledger. Active locations and lineage are derived. No general durable world ledger is wired into scene save. |
| Production | [Factory](../crates/forma-core/src/factory.rs) schedules resource and job IDs from project input, timed changes and completion gates. It projects accepted work through the ledger. | Finite runs and feedback projections are reconstructed in memory. Do not apply a rendered inventory snapshot as another transaction. Durable reservations and restart remain #114 and #115. |
| Portable job | [Job](../crates/forma-core/src/portable.rs) validates guided state and a dwell checkpoint. Job ID, revision, ancestor digests and registry hash constrain continuation. | Hosts transport the serialized job. Check `accepts` before replacing a lineage. A fork records its origin and resets the new job revision. This does not package an arbitrary running factory. |

## Rules for connecting the owners

1. Resolve workspace, world, scene, authored revision and instance before resolving
   the asset pin. Two instances can share a manifest. Never use that manifest as
   a control target. A local workspace UUID is a storage identity, not a portable
   world ID. Preserve world and run IDs explicitly in the future #106 manifest.
2. Route human and agent edits through the same editor. Check the expected
   revision under the owning session's write guard. Commit only the prepared
   candidate. A competing stale edit must refresh. An identical command retry
   returns its receipt in that session. A changed payload fails. Refuse live
   publication and unresolved runtime dependencies. Rebind after replacement.
3. For #105, bind the selected instance and pin to a run, machine package,
   body and joint mapping, runtime epoch and authorized controls. Recheck before
   inference and dispatch. Losing ownership cancels dispatch. Never redirect to
   an example machine. A dispatch acknowledgement alone cannot prove motion.
4. For #106, pause at an agreed tick and persist references to the validated
   owners above in one package. Keep scene, runtime, ledger and job revisions
   separate. Stage and validate all inputs before publication. Reopen paused,
   acquire fresh authority and explicitly resume. A replay stays read-only.
   No credentials or live leases travel with the package.
5. Link completed action receipts to material operations by run and stable
   operation ID. On restart, reconcile unresolved external effects before retry.
   Neither an expired epoch nor a new editor can provide durable deduplication.
   Until those records are available, refuse automatic continuation of uncertain
   operations. A new instance cannot inherit another fixture's verification.

## Reproduce the first regression

Use Rust with the wasm32-unknown-unknown target, wasm-bindgen-cli 0.2.108,
Python 3 with Playwright and Chromium. Set CHROME_PATH for a system browser.
Run from the repository root.

```sh
cargo build --locked -p forma-wasm --target wasm32-unknown-unknown
export FORMA_WORLD_BINDINGS="$(mktemp -d)"
wasm-bindgen --target no-modules --out-dir "$FORMA_WORLD_BINDINGS" \
  "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/debug/forma_wasm.wasm"
cargo test --locked -p forma-core --test world_ownership -- --include-ignored --nocapture
```

The [native fixture](../crates/forma-core/tests/world_ownership.rs) places west
and east presses on the same synthetic v1 pin. A native publication changes only
east to v2 and preserves placement. Active simulation and an unresolved runtime
guard independently block replacement. A separate trial starts from both v1
pins, edits east's **authored placement** in [offline Chromium](../scripts/portability/world_scene.py),
reopens the result in a fresh context and returns it to Rust. Compare the entire
scene, receipt and next publication with uninterrupted native editing. The test
prints the returned snapshot, receipt, browser version and rejection codes.

This checks scene JSON and synthetic metadata only. It does not transfer CAD
bytes, actuate a press, exercise an agent, or restore a production run. The
remaining proof requires #105 machine binding, #106 package transfer and the
spacer fixture comparison across a checkpoint.
