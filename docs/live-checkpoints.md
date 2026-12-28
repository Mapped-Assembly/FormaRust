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

## Compatibility

| Package | Supported operation |
| --- | --- |
| `forma.scene-package/1` | Existing native `package export` and `package import` for authored scenes, pinned CAD and manufacturing attachments. No live tick. |
| `forma.scene-package/2`, profile `interactive-position/1` | Native `live` and offline or service-backed Studio. MuJoCo 4.1.0 on both ends, complete integration mask 32767, one self-contained model.xml, instance controls and measured position moves. |
| Guided portable jobs | Continue using the existing guided job importer and dwell contract. |

The live profile preserves the authored scene inside the observation document.
It does not bundle separate CAD source trees, external model assets, material
lots, inventory or reservations. Active contacts, faulted/cancelled workcells
and hardware controllers are outside this profile. The verification budget
is 100,000 integrated ticks and 256 actions. Use trusted inputs. The hashes
check file integrity and do not authenticate the author.

## Archive and restore contract

The shared Rust ZIP reader checks portable paths, unique names, central
directory counts, an aggregate 256 MiB limit and a 32 MiB per-file limit.
`package.json` contains `schema` and `files` mapping each payload name to
`bytes` and `sha256`. The five mandatory members are the original
`machine-package.json`, `configuration.json`, `observation.json`,
`model.xml` and a Rust-encoded `run.json`.

| Run fields | Meaning |
| --- | --- |
| `profile`, `engine`, `spec`, `target` | ABI and initial workcell binding, including world, run, scene revision, pin, configuration digest and epoch |
| `tick`, `revision`, `timestep`, `remainder` | Integrated steps, runtime revision, seconds per step and fractional clock carry. Accepting a command increments the revision without integrating a tick. |
| `moves` | Ordered requests with per-move instance, outcome, receipt time and terminal axis readings. Historical agent request IDs use their original dispatch revision. |
| `elapsed`, `satisfied`, `controls`, `integration` | Action clock, dwell entry time, actuator goals and the complete solver vector including velocities and warm start |
| `remaining` | Up to 31 unissued numeric waypoints bound to the last move's machine |

Opening reconstructs the scheduler by checking the recorded requests in an
isolated simulator from the pinned initial state. Load time grows with tick
count. The host checks the full integration vector for exact numeric equality
before installing the saved state. A different solver result fails the import.
No ticks are charged to the restored run during verification. The worker
publishes its first frame frozen. The old epoch records provenance, and no
live agent is attached. Reopening preserves run identity. Running multiple
copies of a file creates independent simulations without coordination between
hosts.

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
target/debug/forma-service live move target/live-checkpoint/xy west '{"axis-west":150,"y-west":60}' 173 target/moving.forma.zip
```

`live resume` advances at most the specified ticks, stopping at the next
action boundary. `live next SAVE TICKS NEW_SAVE` explicitly authorizes the
first remaining waypoint at idle. Output uses a temporary file on the
destination filesystem and refuses to overwrite any existing file.
