# Live workcell checkpoints

In Studio open **Machine agent**, choose a trusted workcell and start a move.
Click **Save & pause** during motion, dwell or idle. Wait for the
`workcell-tick-N.forma.zip` download to finish before closing the tab.
Open a blank Studio and use the checkpoint file picker under **Machine agent**.
The file contains the workcell, so the original directory can stay offline.

Check the displayed tick and measurements. **Step one tick** advances an
in-flight move by one model timestep and stays paused. **Resume** releases
the clock. A completed move stays idle. To continue an interrupted program,
select the indicated instance, start a fresh session, review **Remaining
steps** under **Saved programs** and click **Run steps**. A new move replaces
the pending sequence. No browser prompt, model, session nonce or executable
policy is needed to restore a checkpoint.

## Fork a paused run

Use **Save & pause** and then **Fork paused run** to try an alternative from
the displayed tick. The child opens paused. Check its run ID, parent and fork
tick under **Machine agent**. Hover over the parent to see the SHA-256 digest
of the exact capture used for this fork. **Recover previous world** restores
that capture. Download each branch separately to keep it beyond the next
replacement. A child has no live session. Resume to finish any in-flight move
or attach a new session to issue a goal or review remaining steps.

The native command accepts a checkpoint or a live slot and writes a new
archive without overwriting any existing file. For the two alternatives in
[#343](https://github.com/Mapped-Assembly/FormaRust/issues/343), start from
the tick-937 control produced by `scripts/portability/live_checkpoint.py`.

```sh
forma-service live fork control.forma.zip left.forma.zip
forma-service live fork control.forma.zip right.forma.zip
forma-service live move left.forma.zip west '{"axis-west":5,"y-west":60}' 300 left-1237.forma.zip
forma-service live move right.forma.zip west '{"axis-west":120,"y-west":60}' 300 right-1237.forma.zip
forma-service live inspect left-1237.forma.zip
forma-service live fork left-1237.forma.zip grandchild.forma.zip
```

Both moves reach tick 1237 and revision 1239. Compare the measured west X
positions (about 93.800 and 120.043 mm) by run and request ID. The child
copies the solver vector, pinned workcell inputs, inventory, reservations,
factory schedule and pending steps. Completed actions retain their original
run and request IDs. A move still in progress and new moves use
`<child-run-id>-history-<dispatch-revision>`. Inventory operations keep their
existing journal keys for retries. The response identifies the branch.

### Identity and compatibility

Ordinary save, import, step and resume preserve identity. The original
configuration and observation describe the root workcell. Compatible v2
saves without `lineage` are roots and keep their existing serialization.
Position, factory, inventory and transfer workcells have instance run IDs.
Cartesian-only saves have no instance run ID and continue to support ordinary
resume. Readers predating this feature reject a child with the additional
`lineage` field. Keep the original parent for those readers.

Each fork appends one entry to `run.json` in oldest-first order. It records
`run_id`, `parent_run_id`, `parent_sha256`, `fork_tick`, `fork_revision` and a
fresh public nonce. A run can have up to 32 ancestors. The shared Rust
reader checks the chain against the root, selected run, immutable inputs,
command prefix and request owners. Both hosts also replay the checkpoint
before publishing it. To independently verify a claimed parent, compare
its exact ZIP digest with `parent_sha256`. Recompressing that parent changes
the digest. These checks provide integrity without authenticating a sender.

## Replace and recover a world

In **Machine agent → Replace world**, select another trusted live archive.
Selecting a file pauses the current worker at its next complete tick. The
file picker itself does not stop time. Studio captures the outgoing workcell
with remaining steps and saves it locally before reading the new file.
It checks the incoming archive, reconstructs physics and factory state,
discovers the machines and renders the first frame on a separate canvas.
The original worker, selection and canvas remain active until the browser
commits both checkpoint records in one IndexedDB transaction.

On failure, check the reported tick, retry, download **Save & pause** or
choose **Resume**. No automatic resume occurs. On success the new world
opens paused and the old session ends. **Recover previous world** exchanges
the worlds using the same validation. On a blank page **Reopen last import**
loads the last locally committed checkpoint. This includes the outgoing
tick after a failed replacement if the initial backup succeeded. These
records are snapshots at import time. Subsequent steps never autosave.

Storage is shared by tabs on the same browser origin. The last committed
replacement wins. If storage is unavailable or full, replacement stops
with the original world still in memory. Download it before closing. A
different host, browser profile, service port or cleared site data can
make recovery records unavailable. Keep portable downloads for durable
or cross-device recovery.

### Native live slots

Use a dedicated new directory. Each generation is an ordinary live archive.
The native host validates the complete simulation before writing into the
slot, takes an exclusive lock, syncs and checks the staged bytes, then
publishes the next numbered generation without overwriting the current file.
Only published names count. Interrupted temporary writes are ignored. Normal
cleanup retains the newest two generations. Do not edit the slot by hand.

```sh
target/debug/forma-service live import target/live-checkpoint/start.forma.zip target/workcell-slot
target/debug/forma-service live inspect target/workcell-slot
target/debug/forma-service live import target/live-checkpoint/plain.forma.zip target/workcell-slot
target/debug/forma-service live recover target/workcell-slot target/restored.forma.zip
target/debug/forma-service live import target/restored.forma.zip target/workcell-slot
target/debug/forma-service live resume target/workcell-slot 1 target/continued.forma.zip
```

`recover` validates and exports the previous generation to a new file, even
when the current generation cannot be opened. Explicitly import that file
to make it current. Reading a slot, stepping and issuing moves leave the
slot unchanged. Only `live import` advances it. A failed write leaves the
previously committed tick in place.

The portability test forces a truncated input, a graphics failure, an
IndexedDB abort after a successful write request, and a partial native
write on POSIX. It compares the retained tick 173 archive and tick 174
continuation byte for byte, reloads the browser, recovers a displaced
factory and checks a rejected replacement during a two-step program.

## Compatibility

| Package | Supported operation |
| --- | --- |
| `forma.scene-package/1` | Existing native `package export` and `package import` for authored scenes, pinned CAD and manufacturing attachments. No live tick. |
| `forma.scene-package/2`, profile `interactive-position/1` | Native `live` and offline or service-backed Studio. MuJoCo 4.1.0 on both ends, complete integration mask 32767, one pinned MJCF and its declared assets, instance controls and measured position moves. |
| `forma.scene-package/2`, profile `interactive-factory/1` | Same requirements plus a configuration-pinned finite factory project, its capacity and entity reservations, inventory ledger, receipts and outstanding orders. |
| `forma.scene-package/2`, profile `interactive-inventory/1` | Pinned position workcell with an independent virtual inventory revision. Commands, receipts, material history and claims travel with the solver state. |
| `forma.scene-package/2`, profile `interactive-transfer/1` | A single reserved warehouse piece with a pinned pusher and payload. Import reconstructs the measured outcome before accepting the journal. |
| `forma.scene-package/2`, profile `interactive-cartesian/1` | Pinned Cartesian workcell between actions with the tool released. Native interactive sessions and offline Studio preserve measured moves, idle ticks and request IDs. |
| Guided portable jobs | Continue using the existing guided job importer and dwell contract. |

Each live profile preserves the authored scene inside the observation document.
Live saves include declared local assets and allow ongoing physical contacts.
Both hosts replay the history and check the full solver state before accepting
a save. Remote databases, held grasps, faulted or cancelled workcells and
hardware controllers remain outside this contract. The verification budget
is 100,000 integrated ticks and 256 actions. Use trusted inputs. The hashes
check file integrity and do not authenticate the author.

### Cartesian handoff

Start `forma-service interactive PACKAGE.json OBSERVATION.json --save-live FILE.forma.zip`
and send `{"op":"save_live"}` between actions. Choose the archive in Studio's
live file picker, resume, use the Cartesian controls and save again.
Use `forma-service live observe RETURN.forma.zip` to read the result and
`forma-service live hold RETURN.forma.zip 1 NEXT.forma.zip` to advance a tick.
See the [two-cycle spacer trial](golden-epic-locator.md#264-step-4--transfer-between-spacer-cycles).

For preloaded Cartesian stock, the pinned `stock_pulls` configuration maps
each observed blank ID to a target in linear joint millimetres. All stations
use the same axes and their ±0.5 mm target windows must be disjoint. The
scheduler checks the resolved move target before dispatch. It stages a
one-piece ledger transformation at the request tick and publishes it on
completion. Cancellation, timeout and faults discard the staged change.
The new entity preserves the blank material and links to the pull request.
This accounts for commands to declared stations within one simulated run.
Passing through a station does not trigger a pull. Older archives without
a station declaration have no inferred inventory.

### Credential exclusion and older files

The live reader and writer reject credential fields in the three workcell
JSON documents, the run record, editable sources and declared JSON files.
The check includes nested objects and arrays, duplicate keys, escaped keys
and common spelling variants such as `api_key`, `Authorization` and
`refreshToken`. It checks field names, not arbitrary free text, XML or
binary attachments. Review opaque files before sharing. Use host-local
credential storage outside the portable inventory.

For an older workcell that fails this check, remove credentials at the
source, refresh affected asset and configuration pins and export again.
The loader does not silently rewrite signed-off contents. A v1 design
archive opens with [native package import](native-scene-packages.md).
It has no solver state to migrate. Start a new live run from a configured
workcell. Compatible v2 archives retain their original bytes and run ID.
See [Fork a paused run](#fork-a-paused-run) to start an independent trial.

## Editable sources and external files

In a paused workcell, open **World files** and select a file. Both Studio
hosts can download the original bytes. In standalone Studio, choose **Edit
CAD copy** to load the feature tree in Workbench. **Save design** exports
your revision. **Studio** takes you back to the unchanged tick. Workbench
keeps drafts separate by source digest. To simulate changed geometry, rebuild
and pin a new workcell with a fresh run. The old solver state belongs to
the old design.

List every required file under `configuration.json` → `artifacts`. Paths
are relative to the workcell root. Each entry needs a `path` and the
lowercase hexadecimal `sha256` of its original bytes. Include the MJCF
named by `model`, its meshes, textures and height fields, and any source
documents, manifests, STEP files or manufacturing attachments you want
to keep. Undeclared files in the directory stay private. MJCF references
must resolve to declared files through the shared virtual filesystem.
Includes, plugins and network dependencies are unsupported.

For a Workbench v1 source add `"editable_for":{"asset_id":"xy","asset_version":1}`
to its artifact entry, substituting the actual scene asset ID and filesystem
version. Its file hash must match the scene asset's source digest.
Multiple placed instances can use the same source. A second source for that
version is rejected. Unbound `.forma.json` files also open as editable
documents. Rust rebuilds each feature tree before accepting it, subject to
Workbench's 1 MB document and 512,000 byte edit limits. This verifies the
tree and pins, without asserting that an independently supplied mesh was
generated by that tree. Other files are preserved as opaque bytes.

After changing the inventory, recompute the configuration pin in the machine
package and observation. See `add_world` in the [cross-host test](../scripts/portability/live_checkpoint.py)
for a complete example. Running it also produces a recovered `mill` directory
that you can open as a fresh workcell at tick zero.

## Archive and restore contract

The shared Rust ZIP reader checks portable paths, unique names, central
directory counts, an aggregate 256 MiB limit and a 32 MiB per-file limit.
`package.json` contains `schema` and `files` mapping each payload name to
`bytes` and `sha256`. The mandatory members are the original
`machine-package.json`, `configuration.json`, `observation.json`,
all declared artifacts (128 MiB total) and a Rust-encoded `run.json`.
The original four-input format with only `model.xml` remains byte compatible.

| Run fields | Meaning |
| --- | --- |
| `profile`, `engine`, `spec`, `target` | ABI and initial workcell binding, including world, run, scene revision, pin, configuration digest and epoch |
| `world_sha256` | Required for expanded inventories. SHA-256 over inputs sorted by path, each encoded as an 8-byte little-endian path length, path bytes and raw SHA-256 of the file. Excludes the manifest and run. |
| `tick`, `revision`, `timestep`, `remainder` | Integrated steps, runtime revision, seconds per step and fractional clock carry. Accepting a command increments the revision without integrating a tick. |
| `pause_revisions` | Optional ordered list of revisions immediately before explicit scheduler pauses. Each pause and resume pair consumes two revisions and zero solver ticks. |
| `moves` | Ordered requests with per-move instance, outcome, receipt time and terminal axis readings. Historical agent request IDs use their original dispatch revision. |
| `elapsed`, `satisfied`, `controls`, `integration` | Action clock, dwell entry time, actuator goals and the complete solver vector including velocities and warm start |
| `stock` | Required when the Cartesian configuration declares pull stations. The opening pieces, committed events and active inventory must match independent replay. |
| `factory` | Required for the factory profile. Includes the inclusive tick, opening lots, accepted lifecycle events, per-entity inventory, balances, resource capacities, locks, held resources, running and pending job IDs, gate completion ticks and in-flight job ID. |
| `remaining` | Up to 31 unissued numeric waypoints bound to the last move's machine |

`Execution::integrated_steps()` counts physics samples that pass feedback and
timestep validation. All execution snapshots publish this count as `tick`.
Interactive callers can also read it through `live_tick()`. Guarded trials
advance a private copy until the host accepts the candidate. Dwell and shaft
restores use the validated saved tick. Live restore rebuilds it by replay.
A request, pause, resume, cancellation or rejected sample adds no physical time.
Use `runtime_revision` for command authorization. An interactive pause preserves
fractional time already accumulated. The worker's Save & pause freezes the host
between steps and does not issue a scheduler pause.

A cursor without `pause_revisions` retains the original encoding, fork identity
and rule `revision = tick + moves.length`. New writers omit an empty list.
After explicit pauses, capture the resumed run. Replay applies each recorded
pair at a running boundary before accepting the next step or request. The
revision must also account for two changes per pair. A checkpoint supports
up to 100,000 pairs. Inconsistent history, solver time or revision rejects
the checkpoint. Older strict readers reject the additional field.

Opening reconstructs the scheduler by checking the recorded requests in an
isolated simulator from the pinned initial state. Load time grows with tick
count. Replay checks the full integration vector. Position and factory
profiles require exact numeric equality, as do Cartesian runs without stock.
On stock-bearing Cartesian runs, a freely rotating part can accumulate
roundoff across MuJoCo builds. Only free joints identified by the compiled
model admit these absolute replay differences per component.

| Free joint field | Maximum difference |
| --- | --- |
| Position or quaternion | 1e-13 |
| Linear or angular velocity | 1e-12 |
| Solver warm start | 1e-10 |

All other words including time, commanded joints and controls must match
exactly. Archive hashes, receipts and stock validation remain mandatory.
Hosts install the saved values without rounding and read back the full
vector with exact numeric equality. Any failure discards the staged owner.
No ticks are charged to the restored run during verification. The worker
publishes its first frame frozen. The old epoch records provenance, and no
live agent is attached. Reopening preserves run identity. Running multiple
copies of a file creates independent simulations without coordination between
hosts.

## Factory checkpoints

Choose the **mill** folder generated by the test below. Open **Factory state**
to inspect lot sources, on-hand balances, reservations and outstanding jobs.
Select **west** and run the three XY goals in order, in millimetres.

| Goal | Expected effect |
| --- | --- |
| 150, 60 | Release the cut job after the measured move and dwell. Reserve the cloth for wrapping. |
| 5, 100 | Complete wrapping and release the packing jobs. |
| 65, 30 | Advance the shared clock through packing, loading, virtual transport and shipment. |

The generated `configuration.json` adds a `live_factory` object before computing
the configuration digest. Its `project` uses the [finite factory schema](portable-factory.md).
Optional `inputs` schedule hold, resume and cancel commands. Optional `gates`
map job IDs to full axis target maps, for example
`{"cut":{"axis-west":150,"y-west":60}}`. A gated job must have zero duration,
use an authorized machine instance as its capacity-one resource and have no
scheduled cancellation. A matching move must start while that job owns its
reservations. A peer move, a different goal or an incomplete motion cannot
release that job. Timed jobs continue independently on accepted physics ticks.
One factory tick equals one model timestep. An idle workcell advances neither
clock. The project models material transformations and logistics through the
ledger. A measured move verifies position, not the physical transformation
of material or contact with a carton.

The original project and control schedule travel inside the pinned configuration.
Rust reconstructs the ledger from opening stock and accepted events and checks
the full factory projection against the saved tick before publishing the world.
It never applies the event history on top of the saved balances. Quantities in
`inventory` and `balances` are decimal strings to preserve integer precision
in browser clients. Balances include reserved stock until a job commits.

## Reproduce

Use the [native and browser build prerequisites](world-ownership.md#selected-motion-in-a-loaded-workcell)
and Python Playwright with Chromium. Write to new output paths.

```sh
cargo build --locked -p forma-service --features mujoco
bash scripts/build-studio.sh target/agent-studio.html
python scripts/portability/live_checkpoint.py target/agent-studio.html target/live-checkpoint
target/debug/forma-service live inspect target/live-checkpoint/start.forma.zip
target/debug/forma-service live resume target/live-checkpoint/start.forma.zip 1 target/one-step.forma.zip
```

To create a checkpoint from a fresh declaration, or issue a new goal at idle,
use `live move FOLDER_OR_SAVE INSTANCE POSITION_JSON TICKS NEW_SAVE`.
For example, from the generated fixture directory run the following.

```sh
target/debug/forma-service live move target/live-checkpoint/mill west '{"axis-west":150,"y-west":60}' 173 target/moving.forma.zip
```

`live resume` advances at most the specified ticks, stopping at the next
action boundary. `live next SAVE TICKS NEW_SAVE` explicitly authorizes the
first remaining waypoint at idle. Output uses a temporary file on the
destination filesystem and refuses to overwrite any existing file.

## Live inventory journal (#114)

Set `configuration.json.live_inventory` to the opening manifest from the
[inventory contract](portable-factory.md#two-machine-contention-114) before
pinning the configuration. Only machines authorized by the workcell can
participate. This profile exclusively owns its inventory. It rejects a second
finite factory or stock writer. Legacy position, factory and Cartesian
archives retain their original formats.

The opening stock stays in the pinned configuration. The `inventory` field
of `run.json` contains the ordered accepted commands in their receipts, lot
ancestry, current balances, reservations and tool claims. Reopening rebuilds
the journal from the pinned opening and verifies the complete projection.
A rejected request is never committed. An exact retry returns its original
receipt even after the clock advances. New requests must supply the current
simulation tick and expected inventory revision. Inventory transactions do
not advance the clock, dispatch motion or prove a physical material transfer.

With a MuJoCo-enabled native CLI, supply an array of up to 1,024 inputs.
Each request carries JSON text to preserve exact integers. Each advance
steps at most the requested number of ticks and stops at a motion boundary.

```bash
printf '%s\n' '[{"request":"\"inspect\""},{"advance":1},{"request":"\"inspect\""}]' |
  target/debug/forma-service live inventory start.forma.zip next.forma.zip
```

Use a new output path. The CLI prints ordered `inventory_replies` after
publishing the archive. Inspect each reply's `ok` field. A rejected command
leaves the journal unchanged and the batch continues.

In offline Studio open the archive under **Machine agent**. While frozen,
`await window.formaLiveInventory('"inspect"')` returns JSON text from that
workcell's worker. Pass an encoded `apply` or `preview` request to the same
API. Use **Save & pause** to export changes before leaving the page. The
standalone `formaInventory` storage slots are separate and never consulted.

After building the native service and standalone Studio as in the execution
workflow, run the experiment in a new output directory.

```bash
python scripts/portability/live_inventory.py target/agent-studio.html target/live-inventory
```

Both trials begin with the same 1,000 mg blank and reverse the winning
machine. At tick 173 the winner holds the blank and clamp. The other request
was rejected and must retry explicitly. Studio steps to 174, cuts a 600 mg
plate and reserves the remaining 400 mg for the other machine. Native resumes,
cancels the hold and splits the remainder into a washer and ring. The test
compares receipts and complete archive bytes with controls, including the
solver state at tick 937. The workflow uploads the `live-inventory` report
and comparison archives.

### Interrupted physical transfers

For one simulated shipment, declare one stored piece in `live_inventory` and
pin a `live_transfer` in the same configuration. The example from
[the recovery experiment](../scripts/portability/transfer_recovery.py)
uses a guided carton and a separate pusher.

```json
{
  "live_transfer": {
    "id": "pull-1", "owner": "west", "lot": "lot",
    "payload": "carton", "support": "bed",
    "destination": "outbound", "destination_mm": [-750, 0, 0],
    "tolerance_mm": 20, "minimum_support_n": 0.2
  }
}
```

Opening reserves the piece for the pinned machine at revision 1. The source
is the initial payload body position. The two station radii must be disjoint.
Use `"inspect"` through the live inventory interface above. At a completed
motion boundary, submit the current tick and inventory revision.

```json
{"reconcile":{"operation":"resolve","transfer":"pull-1","owner":"west","expected_revision":1,"tick":878}}
```

A push requires positive force on the bound driver and payload pair in a
single complete sample. Both bodies must be known and both
`contact_pairs_complete` and `body_contact_pairs_complete` must equal 1.
Even an unrelated unresolved contact that clears a flag disqualifies that
sample. Missing flags or participants do not establish contact. An omitted
known pair means zero only in a complete report. A partial report neither
creates nor erases an earlier valid push. A later complete push can qualify.

Batch transfers require the same two flags and reject an incomplete frame
immediately because they track uninterrupted support across loads. Dock
transfers use geometry pairs directly, so they require only the geometry
flag and known geometry participants. They retain peak force only for the
current attempt. Neither controller credits a partial push.

Rust requires ten consecutive MuJoCo samples at the same station with
complete contact observations, sufficient support, zero pusher force,
linear speed at most 0.001 m/s and angular speed at most 0.01 rad/s.

| Evidence | Ledger result |
| --- | --- |
| Settled at destination after pusher contact | Dispatch once to the pinned destination. |
| Settled at source | Release the claim and retain the piece. |
| Motion running, insufficient evidence or between stations | Return `UNCONFIRMED` and retain the reservation. The owner can complete a stranded move after the stroke ends. |

Once settled at a station, reconcile before attempting further motion.
A resolved cell is terminal. Exact retries return the same receipt.
Conflicting retries and fresh IDs cannot dispatch again. This profile
rejects virtual writes and caller-supplied verdicts. On import the runtime
replays motion and rebuilds the journal, including the decision if present.
This covers checkpoint recovery in one simulation history. It does not
coordinate separate copies of an archive or verify real hardware.

Run the offline test with the same build and environment as above.

```sh
python scripts/portability/transfer_recovery.py target/agent-studio.html target/transfer-recovery
```

The `transfer-recovery` CI artifact contains the report and comparison
archives for interrupted strokes, pre-commit recovery, lost acknowledgements
and a corrective stroke. The test also transplants a delivery journal into a
stranded checkpoint, refreshes the file hashes and checks that both hosts
reject it while Studio retains the open world.

### Compare two delivery forks offline

Open `FormaRust-Delivery.html` from disk in a recent Chromium browser with
networking off. Choose **A · Blocked** and press **Run**, then repeat with
**B · Recovered**. **Evidence** shows both native references and marks each
branch only after the live worker has matched it. Expand the run identities
to inspect the starting inventory, fork lineage, goals and terminal receipt.
Drag to orbit, zoom, or use the three camera presets.

Both runs start at tick 977 after the first obstruction and withdrawal.
The same 50 g carton is reserved in each independent history. It slides in
X and Z under gravity. The pusher moves through 20, 143 and 20 mm in both
trials. Only the gate lift changes. With the spring gate down, the carton
reaches the target under load and then slides back out of the window.
Raising the gate 80 mm lets the carton settle after release.

| Gate | Final tick | Carton X | Peak gate contact | Reserved | Dispatched |
| --- | ---: | ---: | ---: | ---: | ---: |
| Down | 2385 | −820.721 mm | 2.699 N | 1 | 0 |
| Raised | 2786 | −749.983 mm | 0 N | 0 | 1 |

The graph shows the X projection of the target. The transfer rule checks
the 3D distance within 20 mm of (−750, 0, 0) mm, prior driver contact,
release, complete contact observations, support of at least 0.2 N and ten
consecutive stable samples. The blocked result is `UNCONFIRMED`. Retrying a
successful reconciliation returns the same dispatch receipt. The two
simulation histories do not share an inventory or control real equipment.

- **Live physics** loads the selected fork into a dedicated worker running
  the Rust runtime and MuJoCo 4.1.0 WASM. **Step** integrates one 2 ms
  tick. Playback speed changes batching. Switching forks or pressing
  **Reset** discards the active worker and restores the selected fork paused.
  **Save checkpoint** unlocks only after the result, full per-tick trace
  digest and final archive digest agree with native. Save before switching.
- **Replay** stops the worker. **Frame** and the seek bar inspect native
  samples every five ticks (10 ms), plus the exact terminal tick. Seeking
  creates no motion commands, inventory writes, new proof or checkpoints.
  If the browser cannot start the live worker, select Replay explicitly.

#### Reproduce the delivery build

In the `delivery-branches` artifact of the shared execution workflow,
`delivery-branches/` contains the HTML, inputs, native and browser saves,
screenshots and `report.json`. The sibling `delivery-kit/` contains the
versioned browser runtime and notices. From the extracted artifact root,
use an installed MuJoCo-enabled service with its matching shared library.
The output must be a new file.

```sh
forma-service live html --delivery \
  delivery-branches/parent.forma.zip delivery-branches/blocked.forma.zip \
  delivery-branches/recovered.forma.zip delivery-branches/plan.json \
  delivery-kit delivery.html > delivery-manifest.json
cmp delivery.html delivery-branches/FormaRust-Delivery.html
```

For a fresh fixture on Linux, follow the toolchain and MuJoCo environment
setup in [the shared execution workflow](../.github/workflows/execution.yml).
Install Python Playwright with Chromium for the acceptance harness.
Use a fresh output directory for each invocation.

```sh
cargo build --locked -p forma-service --features mujoco
bash scripts/build-studio.sh target/agent-studio.html
node bindings/studio/build-live.mjs target/delivery-kit --delivery
python scripts/html/verify_delivery_branches.py \
  target/debug/forma-service target/delivery-kit target/delivery-branches
```

Python prepares the example and tests the installed command. Export from
existing inputs and offline use require no Python, network or server. The
delivery profile accepts two distinct unadvanced direct forks, one pending
physical transfer, a controlled gate and three two-axis goals per branch.
Use body-local boxes, spheres or cylinders with direct colors. It supports
up to 32 bodies, 256 geoms and 10,000 additional solver ticks per branch.
The HTML needs Web Crypto, gzip decompression and local blob scripts. Live
mode also needs a worker and WASM. Use a trusted kit and HTML file. Embedded
digests identify bytes and detect corruption, without authenticating the
publisher.

The harness exports twice in isolated directories with identical inputs and
requires identical HTML bytes. Generating new forks intentionally assigns
new run IDs. It independently executes each goal and reconciliation through
the CLI, compares browser checkpoint bytes and inspections, and opens the
file offline on desktop and touch-sized Chromium. The solver trace covers
tick, carton X, linear speed, pusher and gate contacts, bed support and stable
sample count on **every** integrated tick. The report includes file size,
browser version and cold startup measurements.
