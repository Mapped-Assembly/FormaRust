# Forma Studio

Start with an empty browser workspace. Write a mechanical brief, leave **Choose from brief** selected, then click **Build and simulate**. The first test runs automatically. Select a component to highlight it, drag to orbit, and use Pause, Reset or Replay to inspect the motion. The left panel offers STEP, MJCF, the CAD report, both guided journals and the current simulation report.

## Launch on Linux or WSL2

Use a WebGL 2 browser. The prebuilt Linux x86-64 bundle needs glibc 2.39 or newer, libgomp, libstdc++, OpenSSL 3, zstd, Bash, coreutils and curl. It includes the Studio service, llama.cpp and the browser runtime. From the extracted forma-studio directory run

    bash scripts/studio.sh --qwen

Open [http://127.0.0.1:5173](http://127.0.0.1:5173) on the same computer. The first launch downloads [Qwen2.5 1.5B Instruct Q4_K_M](https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF) (1.12 GB) to the Forma subdirectory of the XDG cache and checks its SHA-256. Later launches reuse those weights. Keep the terminal open. Ctrl+C stops the processes.

To explore the bundled finished builds offline without loading any weights, run the following, then use the Projects menu.

    FORMA_WORKSPACE="$PWD/examples" bash scripts/studio.sh

### From the dev checkout

Install stable Rust, Node and npm, curl and a recent llama.cpp with llama-server on PATH. From the repository root run

    rustup target add wasm32-unknown-unknown
    cargo install wasm-bindgen-cli --version 0.2.108 --locked
    bash scripts/studio.sh --qwen

The launcher builds the native service and the Rust browser module and installs the locked browser dependencies if needed. Native MuJoCo is optional. The simulation runs in the browser worker with MuJoCo 4.1.0. Python is only used for the optional test driver.

### Other local models

Pass a local GGUF path instead of --qwen to start llama-server with that file. For an already running provider use

    FORMA_MODEL_PORT=8080 FORMA_MODEL=qwen-local bash scripts/studio.sh

The local server must support OpenAI-compatible POST /v1/chat/completions with JSON schema responses. Use a trusted local machine. Studio binds to 127.0.0.1 and checks the Host and POST Origin. The model service runs separately on loopback without authentication. Avoid publishing either port. Set FORMA_STUDIO_PORT to change the workspace port, FORMA_THREADS for llama.cpp threads and FORMA_WORKSPACE for project storage (default ~/.forma/studio).

## Try these briefs

> Design a mechanical linear positioning stage. Start with a solid steel base 260 mm wide, 110 mm high and 16 mm thick. Mount an aluminum carriage 100 mm wide, 80 mm high and 22 mm thick on the top face of the base with a shallow rectangular pocket. Centre the carriage on the base.

> Build a small mechanical rotary indexing table. Use a stationary steel base and a smaller rectangular aluminum turntable centered on the top face of the base. Rotate the turntable around a vertical bearing.

For measured designs use one sentence per part with material, width, height and thickness in mm. Width and height are in-plane. For a concept without dimensions, review the proposed sizes and the assumptions in the Features download. Unspecified stage dimensions may be constrained to fractions of the supporting plate. Model choices can vary. Check the component list, cuts, materials and selected axis against the brief.

## What runs

The local model proposes a test type, domains, context, decomposition, dimensions, cuts and face mates. Rust validates the guided answers, solves placements, generates STEP solids and replays the decisions to check every STEP file before compiling physics from the same material cells. The browser renders the resulting simulated bodies. Rust/WASM owns the clock, targets, dwell checks and receipts.

- Stock is rectangular with rectangular pockets and through-cuts. Nominal densities cover steel, aluminum, brass and nylon.
- Linear and index tests have one fixed base, one centered top mount and an ideal X slide or vertical hinge. Further descendants move rigidly with the carriage. Base contact is disabled for the ideal guide. The exposed stroke uses the home clearance. Rotary tests use prescribed angles. The position servo uses moving mass or inertia.
- Rigid inspection rotates the entire assembly on an external fixture. Multiple independent axes, bearing friction, drive sizing, production tolerances and GD&T verification are outside this release. A completed run verifies the simulated targets and dwells only.

Every project has a local directory. The guided run and feature stages record attempts before inference and retry the active task up to four attempts. Closing a tab leaves a native build running. If the service stops, restart it with the same workspace, reopen the project and choose **Resume build**. Accepted files are reused after verification. After exhaustion use **Edit as new design**. A completed project reopens with a fresh simulation from the home pose. Download **Run JSON** to keep the current observations and action receipts.

## Reproduce the end-to-end tests

Use a fresh output directory per test. Start Studio once to build the dependencies and leave the local model running. The Python driver starts an isolated Studio service on an ephemeral port. Set CHROMIUM to a local executable to use an existing installation.

    python -m pip install playwright
    python -m playwright install chromium
    python scripts/verify-studio.py target/studio-linear
    python scripts/verify-studio.py target/studio-index --case index

With a native MuJoCo build, add --native /path/to/forma-service to compare each measured position to native execution. See [the browser runtime](browser-runtime.md) and [the recorded test results](../evidence/studio/results.json). Each test submits plain text from a blank tab, checks the generated parts and downloaded STEP hash, examines the fixed and moving body transforms, resets and reruns the task, then starts a blank project. The test requires a real model and uses no canned model responses.

To exercise recovery, terminate the Studio process during the second feature request after the first STEP file appears. Restart with the same workspace. Resume in the browser and compare the source journal, first STEP modification time and feature history before and after. Only the interrupted feature should appear twice.
