> Migration update: the supported browser position-servo task path and local editor now execute in the Rust core through WASM. The older native ownership arrangement below remains only for unmigrated adapters and authoring. See [current browser runtime](browser-runtime.md).

# Shared scene authority and migration ledger

Tracking: [FormaRust #26](https://github.com/Mapped-Assembly/FormaRust/issues/26),
[OI #139](https://github.com/Mapped-Assembly/OpenIndustries/issues/139),
[OpenForma #104](https://github.com/Mapped-Assembly/OpenForma/issues/104).

## Audited baseline

This is a source audit of FormaRust 83ab0b150ad4f46c0fcd3fd42654e5382a45f17b,
OI 81f36232743189477e71a4521d558d521d391969 and OpenForma
f96cd0c230b5d7df9181b957de40433cac16c165. It is not a claim that all three
epics or the installed generate/edit/observe workflow are complete.

## Ownership

| State | Owner | Client behavior |
| --- | --- | --- |
| Committed instance placement, regions, version pins, dependencies, revision | Rust Editor/service | Submit commands or publication; consume snapshots |
| CAD definitions and immutable asset versions | OpenForma authoring | Return artifacts; scene application is a separate Rust operation |
| Integrated job identity, status, cancellation, application | Rust job ledger/service | OpenForma executes one authoring request, returns a result |
| Camera, hover, selection, drag preview | OI or embedding UI | Temporary local state; never save as authoritative scene |
| Machine motion, leases, feedback | OpenForma MachineRuntime | Bind exact assets and consume runtime observations |
| Process-step state and completion | OpenForma ProcessRuntime | Do not infer completion from rendering |
| Legacy standalone scenes | Explicit standalone owner | Never synchronize by dual writes into a Rust-backed scene |

Authored instance placement is not simulated pose. No current Rust adapter authorizes
live physics refresh. Declared runtime/collision/joint/support bindings block asset
replacement; unregistered external state cannot be discovered by the service.
A persisted surface dependency is distinct from the UI's current selection.
The UI read-only checkbox is a client preference, not server authorization.

## Mutation and persistence inventory

Paths below are relative to the named repository, at the revisions above.

| Repository / path / symbol | Caller / storage | Classification and disposition |
| --- | --- | --- |
| FormaRust: crates/forma-core/src/edit.rs, Editor::apply | HTTP apply; in-memory scene/history/receipts | Authority; retain validation, expected revision, retry and simulation gates |
| FormaRust: crates/forma-service/src/http.rs, load / open_saved | OI file load and Python load_snapshot/load_oi; Store | Authority; fixed cached-import bypass described below |
| FormaRust: crates/forma-service/src/http.rs, save | OI Save / Python save; Store::save | Authority; expected revision required, explicit save |
| FormaRust: crates/forma-service/src/http/publications.rs, publish | Client publication; durable intent, scene, jobs, receipts | Authority; retain exact-version validation, dependency checks and atomic recovery |
| FormaRust: crates/forma-service/src/http.rs, mutate_jobs | Submit/cancel and executor lifecycle; jobs.json | Authority; keep generated versus applied distinct |
| FormaRust: crates/forma-service/src/storage.rs, Store | Service startup, saves and recovery; locked data directory | Authority; retain exclusive OS lock and atomic writes |
| FormaRust: python/forma_client/__init__.py, Client | Python/agent callers; no local scene store | Adapter; retain |
| FormaRust: python/forma_client/authoring.py, author | Executor subprocess; OpenForma asset workspace | Adapter; no CAD implementation or host-scene write |
| OI: src/main.tsx, final runtime=rust branch | UI boot | Isolation boundary; RustWorkbench mounts instead of App/cloud initialization |
| OI: src/components/rust-workbench.tsx, connect / submit / save | UI controls; RustClient | Adapter; retain shared commands and exact uncertain-write retries |
| OI: src/components/rust-workbench.tsx, install / refresh / stageTarget | Polling and direct manipulation; React state/refs | Projection/preview; retain last good display and stale-preview cancellation |
| OI: src/lib/rust-scene.ts, renderScene / worldMatrix | Viewport/plan | Derived projection; no source placement replay; migrate schema support under #139 |
| OI: src/main.tsx, App; src/lib/workspace-draft.ts, saveWorkspaceDraft | Legacy editor; draft storage | Standalone; retain isolation, do not delete as an alleged active Rust bypass |
| OI: src/lib/local-scene-session.ts, LocalSceneSession | Legacy local synchronization and recovery journal | Standalone; audit SDK/agent reachability under #139 before retiring any consumer |
| OpenForma: forma_core/assets/local_authoring.py, author_solid_asset / inspect_version | Installed worker; immutable manifests and geometry | Authoring authority; retain, returns artifact identity only |
| OpenForma: forma_core/asset_workspace.py, create_asset_directory / next_asset_version | Authoring; assets/<id>/vN | Asset authority; retain |
| OpenForma: forma_core/control/runtime.py, MachineRuntime | Machine clients and adapters | Runtime authority; retain, no second Rust physics world |
| OpenForma: forma_core/processes/execution/runtime.py, ProcessRuntime | Execution adapters and domain clients | Domain authority; retain |
| OpenForma: forma_core/workspaces/projects/state.py | Project authoring workflow | Separate authoring state; audit callers under #104, do not conflate with host-scene state |

## Confirmed bypass and fix

Previously, load checked a saved scene only when the publication ledger contained its
ID. A saved layout-only scene could therefore be superseded after restart by an old
OI import or Python snapshot, then saved over the durable copy.

All existing durable snapshots now participate in load validation, regardless of
publication history. Exact content matches may reopen with fresh history; conflicting
content returns REVISION_CONFLICT. Matching only the revision number is insufficient.
Corrupt/unreadable durable state returns STORAGE; it is not treated as a new scene.
A publication receipt without its checkpoint still blocks import. To intentionally
copy a scene, use an explicit new ID. Existing live scenes remain create-only.
No wire-format change or migration of existing files is required.

## Recovery contract

- Layout commands and their retry receipts/history live in one Editor session.
  Explicit save persists the scene, not layout receipts or undo history.
- After restart, use open_saved. A stale cached import cannot replace saved state.
  Unsaved layout edits remain intentionally non-durable. Do not blindly retry an
  uncertain pre-restart layout command: read the reopened scene first.
- Jobs have durable identity/lifecycle; interrupted work is recovered without blind
  authoring replay. Publication has durable receipts and redo intent.
- Publication is an undo/redo barrier. Revert is another validated publication.
- One service may own a data directory, enforced by the existing exclusive lock.
  The workspace-ID/session handshake now rejects stale writes across restart
  or service replacement. See docs/http.md; reconnect explicitly and review state.
- Client-local caches must never become fallback authorities during disconnect.

## Compatibility evidence and gaps

| Component | Inspected contract | Evidence / limitation |
| --- | --- | --- |
| Rust service | protocol 1; snapshots 0.1.0, 0.2.0, 0.3.0; commands 0.1.0 | Core and real HTTP tests; additive import guard |
| Python Client | protocol 1, no local mutation engine | Real service persistence/HTTP tests |
| OI audited main | renderScene requires snapshot 0.1.0 | Source inspection; not compatible with generated 0.2.0/semantic 0.3.0 scenes yet |
| Installed OpenForma adapter | exact openforma==0.4.3+assetjobs.1, forma.solid-asset/1 | Existing adapter pin; optional CAD integration must be run in its configured environment |
| Installed layout demo | OI pinned in .github/workflows/demo.yml | Separate existing workflow; not evidence of full authoring/UI compatibility |

Do not advertise the inspected OI main as a compatible generated-asset consumer.
The coordinate goldens in fixtures/coordinate-golden.json and
fixtures/parent-frame-golden.json, contracts/editing tests and real HTTP tests
remain the reusable contract evidence. No competing schema package is introduced.

## Delivery ledger and remaining gates

- [x] Audit the move/author/save/restart paths across all three repositories.
- [x] Preserve the existing OI mode isolation and OpenForma authoring/runtime boundaries.
- [x] Replace publication-only import protection with protection for every durable scene.
- [x] Regress stale OI/native imports, forged equal revisions, corrupt saved data,
      exact reopening and explicit copies; retain existing second-writer lock checks.
- [ ] FR-2: complete the all-entry-point/runtime/read-only policy audit beyond this slice.
- [x] FR-3 identity slice: persistent workspace ID, service epoch and mandatory write
      preconditions; Python/OI clients negotiate and retain identity. Broader schema
      conformance remains FR-4.
- [ ] FR-4: coordinate OI schema/version/geometry conformance and installed package matrix.
- [ ] FR-5: decide and implement durable layout retry semantics if required; current
      session-only receipts are explicitly documented above.
- [ ] FR-6 / #16: run the complete installed generate/edit/observe/restart scenario,
      including disconnection/bypass checks through all exposed consumers.
- [ ] #139 / #104: audit SDK/MCP/editor entry points beyond this vertical slice;
      migrate confirmed duplicates and retire them only after consumer parity.

No legacy code was deleted merely because it stores state. This change removes one
incorrect authority decision. #26 stays open until the remaining release gates and
linked repository work are complete.
