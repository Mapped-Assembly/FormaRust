# Native manipulation baseline for #135 and #138

This P1 experiment runs the same opaque production policy as #137 in three fresh FormaRust sessions. The fixtures supply different stock, transformations, tool reservations and exact goals. The agent receives only the remapped public order. Neither the policy nor skill dispatch reads a project name. The path stem is used only to name the evidence folder.

## Reproduce

On Linux with Python 3.12 and the repository Rust toolchain, run from the repository root. Use an empty output path. The default requires no inference credentials.

```bash
python -m pip install mujoco==4.1.0
lib=$(python -c "import mujoco,pathlib;print(pathlib.Path(mujoco.__file__).parent/'libmujoco.so.4.1.0')")
sdk=$(mktemp -d)
ln -s "$lib" "$sdk/libmujoco.so"
ln -s "$lib" "$sdk/libmujoco.so.4.1.0"
export MUJOCO_DYNAMIC_LINK_DIR="$sdk" LD_LIBRARY_PATH="$sdk"
cargo build --release --locked -p forma-service --features mujoco
python scripts/test_physical_sandboxes.py
python scripts/physical_sandboxes.py target/release/forma-service /tmp/forma-p1 \
  fixtures/production/{shelter,freight,brackets}.json --seed 0
```

The CLI fails on any unverified episode. Each folder contains the pinned native fixture, compressed session with observations and decisions, and a report with body provenance, simulated time and replay outcome. Use a new output root and change the seed to vary positions and identifiers. A new compatible order requires only a JSON file.

## Physical contract

- Start with one free 25 g cube per resource unit. Up to 11 units fit the staging grid with one free cell. Every accepted operation consumes one or more lots and produces one lot. Reserved tools must exist separately and remain in the world.
- For a multi-input batch, keep the largest input stack in place. Transport the other lots one body at a time, top first. For a single-input batch, move the entire lot to an empty cell. Reconcile after every transfer. Do not set simulator state to the predicted result.
- The shared gantry uses native trajectory previews, gripper commands, moves and waits. Require at least 35 mm retained lift with bilateral grip for half a second. During the final half second require release, low velocities, positions within 5 mm, and measured contact reactions within 0.02 N of the weight above each support. The host rejects missing or duplicated bodies. A fresh native process must reproduce the command results.
- Only then does the experiment count a successful material-handling run. The semantic mapping from a supported lot to its resource label is an abstraction. All three trials use the same kind of gantry and cubes. A supported stack does not establish that fabric was tensioned, freight was sealed, a fixture functioned as tooling or a bracket was drilled. Those claims need separate physical affordances and evaluators. These public trials do not establish blind generalization.

## Optional model policy

Set FIREWORKS_API_KEY outside the repository and append --fireworks-model with a chat model identifier to opt in. This sends the current opaque order to Fireworks and may incur charges. The same prompt requests a single operation index, capped at eight calls per order. Invalid or unavailable actions fail the episode. There is no planner fallback. Native replay performs zero inference. The default policy uses the unchanged FormaRust planner with an eight-action limit and a 256-state search bound. Keep planner and live-model results separate.
