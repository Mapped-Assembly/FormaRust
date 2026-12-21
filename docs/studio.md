# Forma Studio

Start with an empty browser workspace. Write a mechanical brief, leave **Choose from brief** selected, then click **Build and simulate**. The first test runs automatically. Select a component to highlight it, drag to orbit, and use Pause, Reset or Replay to inspect the motion. The left panel offers STEP, MJCF, the CAD report, both guided journals and the current simulation report.

## Standalone browser edition

Open the generated **forma-studio.html** directly in a recent desktop Chromium browser with WebGL 2 and IndexedDB enabled. It works from disk. Once the HTML and [Qwen2.5 0.5B Instruct Q4_K_M](https://huggingface.co/Qwen/Qwen2.5-0.5B-Instruct-GGUF/resolve/main/qwen2.5-0.5b-instruct-q4_k_m.gguf?download=true) are on your computer you can disconnect from the network. The model is a separate 491 MB file. Use trusted GGUF weights.

1. Under **On-device model**, select the downloaded GGUF. The browser reads it locally. Only the explicit model download link needs internet access.
2. Describe a machine or click **Try an example**. For a measured assembly write one complete sentence per part. Specify the width, height and thickness in mm and the material. Specify one centered moving stage on a fixed bed.
3. Click **Build and simulate** and keep the tab open. CPU inference can take several minutes. The sidebar shows the active task, time spent and accepted components. Review proposed dimensions and features before relying on them.
4. Select **Stop and save** to interrupt a build. To continue after reopening, choose the project in the same browser profile, reselect the GGUF and click **Resume build**. Each interrupted request spends one attempt. The guided and feature journals have separate attempt budgets per task.
5. Reopen a finished design from **Projects** to simulate from the home position without selecting a model. Export individual solids or the assembly as STEP, the MJCF model, both journals, the CAD report and **Run JSON**. Clearing site data, switching browser profiles or moving the file can make existing projects inaccessible. The browser stores the design checkpoint and accepted STEP bytes, not the GGUF or a running simulation tick.

### Runtime boundary

The HTML embeds Forma's Rust/WASM module, the MuJoCo 4.1.0 WASM engine, wllama and a CPU build of llama.cpp. No native service, model server, API key, Python, OCCT or GPU inference is needed to use the file. The sampler reads the selected GGUF in a dedicated worker. Network connections are blocked by the page policy. Studio uses local Blob URLs to load the embedded workers and modules.

The Rust session owns requests, answer validation, attempt accounting, feature placement, geometry generation, STEP digests and machine compilation. Measured statements stay bound to their original dimensions and materials. For two measured parts the model identifies the base and Rust derives the one connecting mate. Larger measured assemblies use model-proposed parent and child numbers. Inferred designs without dimensions use the general decomposition and sizing workflow. The sampler receives a constrained JSON schema with shorter instructions for CPU inference. A second worker runs the same Rust/WASM and MuJoCo simulation used by the service-backed workspace.

### Build the HTML from dev

Use stable Rust, wasm-bindgen CLI 0.2.108, Node with npm, Bash, curl, sha256sum and unzip. The build installs the dependencies pinned by both browser lockfiles. The first build downloads an upstream MuJoCo archive for license texts only. It verifies the checksums and extracts the notices without executing anything from the archive.

    rustup target add wasm32-unknown-unknown
    cargo install wasm-bindgen-cli --version 0.2.108 --locked
    bash scripts/build-studio.sh

Open the resulting file at `target/forma-studio.html`. Pass an output path to the build script to use a different file name. Keep generated HTML and model weights out of Git.

### Verify the standalone build

The driver uses Python 3.11+ and Playwright for testing only. Set CHROMIUM to a local executable to use an existing Chromium installation.

    python -m pip install playwright
    python -m playwright install chromium
    python scripts/verify-browser-studio.py target/forma-studio.html /path/to/model.gguf target/browser-test --interrupt

Use a new output directory. The test starts an offline profile and loads the file directly. It enters the measured brief below, reloads during carriage inference, checks that only that task is retried, verifies STEP and body observations, and reruns the completed project without loading the model. It fails on external requests. See [the recorded browser run](../evidence/studio/browser.json).

## Service-backed edition on Linux or WSL2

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

In the service-backed edition every project has a local directory. The guided run and feature stages record attempts before inference and retry the active task up to four attempts. Closing a tab leaves a native build running. If the service stops, restart it with the same workspace, reopen the project and choose **Resume build**. Accepted files are reused after verification. After exhaustion use **Edit as new design**. A completed project reopens with a fresh simulation from the home pose. Download **Run JSON** to keep the current observations and action receipts.

## Reproduce the service-backed tests

Use a fresh output directory per test. Start Studio once to build the dependencies and leave the local model running. The Python driver starts an isolated Studio service on an ephemeral port. Set CHROMIUM to a local executable to use an existing installation.

    python -m pip install playwright
    python -m playwright install chromium
    python scripts/verify-studio.py target/studio-linear
    python scripts/verify-studio.py target/studio-index --case index

With a native MuJoCo build, add --native /path/to/forma-service to compare each measured position to native execution. See [the browser runtime](browser-runtime.md) and [the recorded test results](../evidence/studio/results.json). Each test submits plain text from a blank tab, checks the generated parts and downloaded STEP hash, examines the fixed and moving body transforms, resets and reruns the task, then starts a blank project. The test requires a real model and uses no canned model responses.

To exercise recovery, terminate the Studio process during the second feature request after the first STEP file appears. Restart with the same workspace. Resume in the browser and compare the source journal, first STEP modification time and feature history before and after. Only the interrupted feature should appear twice.
