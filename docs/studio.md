# Forma Studio

The standalone edition includes a [CAD workbench](workbench.md) for sketching, feature editing, assembly mates and local model proposals. After a supported build, choose **Edit machine**, change the dimensions, then **Simulate** to [run the regenerated solids](workbench.md#edit-a-generated-machine-and-rerun-it) as a new project.

Start with an empty browser workspace. Write a mechanical brief, leave **Choose from brief** selected, then click **Build and simulate**. The first test runs automatically. Select a component to highlight it, drag to orbit, and use Pause, Reset or Replay to inspect the motion. The left panel offers STEP, MJCF, the CAD report, both guided journals and the current simulation report.

## Machine agent sessions

Open **Machine agent** in a blank Studio workspace. Choose a trusted workcell
folder containing `machine-package.json`, `configuration.json`, `observation.json`
and the pinned model files. Opening the panel alone starts no simulation,
loads no example and makes no model request. A workcell needs explicit
[instance controls](world-ownership.md#selected-motion-in-a-loaded-workcell).
Ordinary guided CAD projects keep their existing task controls.

1. Choose a machine under **Machines**. Orange marks the selection. Click
   **Start session** and check the instance and axes shown under **Bound to**.
2. Enter an absolute position for each axis in its displayed units and click **Move**.
   Alternatively, in standalone Studio, open **Use a local model**, choose a
   trusted GGUF and enter an instruction such as “Move to 80 mm”. **Ask and
   move** authorizes one simulated move. The model gets the current position,
   limits, units and revision. It proposes one number per bound axis. Rust checks the
   session, revision, declared action and limits before accepting the command.
3. Select another copy while the first is moving. The highlight follows
   selection and the session stays bound. Check the measured terminal receipt.
   **End session** at rest releases the binding. Start another session to use
   the new selection on the same clock. A late model answer from a released
   session is discarded. **Cancel run** during motion terminates that run.
4. Use **+ New** to leave the workcell. Reopening starts from the initial
   state. Select a machine to see its **Local session history**. Start a new
   session before running any saved moves.

The trusted observation scope grants the original `control.instance_id`.
To permit switching, declare additional IDs in `scope.agent_instances` and
include their body mappings in `scope.bodies`. Merely seeing a peer body
does not grant control. Each choice needs one authorized position
action with one numeric parameter per axis. Unsupported bindings fail closed.
These controls run in the Studio worker independently of the HTTP SO-101 example.

### Save and replay a program

Open the **xy** example below and bind **west**. Open **Saved programs**,
enter 70 and 30 mm, then click **Add current goal**. Repeat with 20 and 65 mm.
Review the ordered list, enter a name and click **Save copy**. Select that
program again after reopening the folder and click **Run steps**. **Undo step**
edits the draft. **Delete saved** removes the selected copy.

A program contains 1–32 complete absolute goals. Rust checks the entire list
against the active binding, current revision, package limits and remaining
action budget before the first move. Each step is one coordinated action.
Studio only sends the next goal after the previous measured completion,
using the receipt revision. Cancellation, failed checks or lost connections
stop playback. Prior moves remain part of the simulation.

Programs and the latest 100 move records per binding use browser local storage.
Reopen the same file or service origin in the same browser profile with the
same world, scene revision, instance, configuration digest and axis descriptors.
Changing the run ID in the configuration also changes that digest. File URL
storage depends on browser policy. Studio warns if storage is unavailable.
Clearing site data erases these records.

History keeps a short session label, requested goals, action IDs, outcomes
and measured positions for the bound axes. An interrupted move without a final
receipt stays unconfirmed. The history never restores a live session, model,
prompt or simulation state. Nothing runs when you load a program.

### Pause and reopen a live workcell

Click **Save & pause** and wait for the ZIP download. In a blank Studio open
**Machine agent**, choose that file and check the paused tick. Use **Step one
tick** or **Resume**. See [live checkpoints](live-checkpoints.md) for supported
workcells, outstanding programs and the native CLI.

### Reproduce the two-copy test

From the repository root with Python Playwright installed, generate the
[slide, hinge, XY and mill examples](../scripts/portability/studio_sessions.py) in a new
directory. Choose any child folder in Studio. In **mill**, open **Factory state**
and follow the [three mill goals](live-checkpoints.md#factory-checkpoints).

```sh
python3 scripts/portability/studio_sessions.py --examples target/agent-cells
```

Run the test against a [standalone build](#standalone-browser-edition) with
Chromium installed for Playwright. Set `CHROME_PATH` to use a system binary.
The optional `--gguf /path/to/model.gguf` flag runs the first slide goal
through local inference. Model answers can vary.

```sh
python3 scripts/portability/studio_sessions.py --studio target/forma-studio.html
```

## Standalone browser edition

For a single part, open **Part library** in the blank workspace. Pick a design, set the dimensions in millimetres and select **Build part**. This path works without weights. Use **+ New** to try another part. See [part library and inspection](#part-library-and-inspection) for the local model path.

Open the generated **forma-studio.html** directly in a recent desktop Chromium browser with WebGL 2 and IndexedDB enabled. It works from disk. Once the HTML and [Qwen2.5 0.5B Instruct Q4_K_M](https://huggingface.co/Qwen/Qwen2.5-0.5B-Instruct-GGUF/resolve/main/qwen2.5-0.5b-instruct-q4_k_m.gguf?download=true) are on your computer you can disconnect from the network. The model is a separate 491 MB file. Use trusted GGUF weights.

1. Under **On-device model**, select the downloaded GGUF. The browser reads it locally. Only the explicit model download link needs internet access.
2. Describe a machine or click **Try an example**. For a measured assembly write one complete sentence per part. Specify the width, height and thickness in mm and the material. For multiple axes use the [ordered stack format](#coordinated-inspection-stages).
3. Click **Build and simulate** and keep the tab open. CPU inference can take several minutes. The sidebar shows the active task, time spent and accepted components. Review proposed dimensions and features before relying on them.
4. Select **Stop and save** to interrupt a build. To continue after reopening, choose the project in the same browser profile, reselect the GGUF and click **Resume build**. Each interrupted request spends one attempt. The guided and feature journals have separate attempt budgets per task.
5. Reopen a finished design from **Projects** to simulate from the home position without selecting a model. Export individual solids or the assembly as STEP, the MJCF model, both journals, the CAD report and **Run JSON**. Clearing site data, switching browser profiles or moving the file can make existing projects inaccessible. The browser stores the design checkpoint and accepted STEP bytes, not the GGUF or a running simulation tick.

### Runtime boundary

The HTML embeds Forma's Rust/WASM module, the MuJoCo 4.1.0 WASM engine, wllama and a CPU build of llama.cpp. No native service, model server, API key, Python, OCCT or GPU inference is needed to use the file. The sampler reads the selected GGUF in a dedicated worker. Network connections are blocked by the page policy. Studio uses local Blob URLs to load the embedded workers and modules.

The Rust session owns requests, answer validation, attempt accounting, feature placement, geometry generation, STEP digests and machine compilation. Measured statements stay bound to their original dimensions and materials. For two measured parts the model identifies the base and Rust derives the one connecting mate. Measured XY and XYC machines use an ordered stack. Other larger measured assemblies use model-proposed parent and child numbers. Inferred designs without dimensions use the general decomposition and sizing workflow. The sampler receives a constrained JSON schema with shorter instructions for CPU inference. A second worker runs the same Rust/WASM and MuJoCo simulation used by the service-backed workspace.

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

## Part library and inspection

The library contains 20 parametric designs. Change diameter or width and height, length or thickness, bore where available, and material. **Section** shows the axial profile on turned parts. **Build part** journals the explicit inputs and goes through the same Rust validation, checkpoint, STEP export and simulation as the guided path.

| Process | Designs |
| --- | --- |
| Turning | V pulley, double sheave, flanged bushing, hose barb, stepped shaft, taper nozzle, bell reducer, cable spool, guide roller, seal housing, finned sleeve, flywheel |
| Milling | Mounting flange, slotted link, motor mount, inspection bezel, vent grille, socket tray, ported block, coupling disc |

For local inference, choose **Use as brief**, load the GGUF and select **Build and simulate**. The model interprets a single measured sentence and must confirm the catalog name and bore. **Choose from brief** also runs motion selection. Use this format and keep the displayed dimensions in the same order.

> Build a brass hose barb 42 mm wide, 42 mm high and 78 mm thick with a 13 mm bore.

The [Rust catalog](../crates/forma-core/src/guided/cad/catalog.json) fixes the feature layout. Turned sections give successive percentages of outer radius and axial length, with zero radius denoting the bore wall. Milled cuts give mirrored center offsets as percentages of width and height, two spans relative to the shorter side, and depth relative to thickness. A depth of 100 cuts through. Bore and stock dimensions must leave room for the profile and cuts. Extra operations such as threads and keyways are outside this grammar.

### Material and motion checks

Each library part has a nominal spacing check before export. The inspection policy reserves 0.05 mm per opposing surface and requires at least 0.50 mm remaining. These trial values are assumptions, independent of material or process. Milled parts use rounded contour distances between cutters, clearance to the stock boundary, and blind pocket floors. Turned parts use the minimum distance between nonadjacent segments of the axial section. This conservative check also limits groove widths and short lands. The CAD report gives both nominal and lower-bound spacing. A small positive gap alone is insufficient.

An inspection spindle turns to −60°, home, +75° and home. All library parts use the same position servo, with a 2 N·m torque limit, 0.005 kg·m² armature inertia and 0.015 N·m·s/rad drag. A heavy part can time out. The fixture tests rotation only, except for the **mounting flange**.

The flange uses eight equally spaced through holes on one pitch circle. Try Ø132 mm, 13 mm thick and a 64 mm bore. An 88.42 mm bore leaves only 0.01 mm of material and must fail. The corrected pattern changes the old flange STEP bytes. Rebuild earlier flanges from the original dimensions in **+ New**. Replay rejects old geometry that differs from the current definition.

Rust checks all eight locations and diameters against the mating fixture. Its nominal radial clearance is 0.10 mm. The assumed radius allowance is 0.015 mm for each side with another 0.03 mm of relative position error, leaving 0.04 mm in the worst case. An orange pin at the +X hole belongs to the fixture, so it appears in the simulation only. Its passive follower has a 140 g hub, a 60 g carriage, a return spring and damping. A spherical pin section and two tangent stops approximate small angular play around that hole. The visual mesh is excluded from collision to keep the convex hull from sealing the holes.

Each dwell checks follower orientation, speed and penetration. At both nonzero targets the corresponding stop must also sustain at least 0.01 N of normal force. The STEP audit compares the measured torque to the spring reaction at those dwells. The test covers one loaded pin in two directions. It does not establish full assembly fit, GD&T conformance, stress, fatigue life, cutter access or suitability for manufacture.

### Verify the part library

Use a fresh directory and the Playwright setup above. Open Cascade is an independent test reader only. Studio generates STEP and the MuJoCo model in Rust/WASM, including when offline.

    python -m pip install cadquery-ocp==7.8.1.1.post1
    python scripts/verify-studio-parts.py target/forma-studio.html target/parts-test
    cargo run --locked -p forma-core --example verify_studio_parts -- target/parts-test

The browser test checks every design at 1× and 1.5×. It downloads the exports and checks closed solids, bounds, bores, volume scaling, mass properties and four motion receipts. The reader sections the actual turned STEP across the faces away from seams. For milled parts it checks the rounded walls, including hole coordinates, slot endpoints and pocket depths. It compares these measurements with the requested catalog dimensions. Groove counts for the two pulleys and the flange bolt circle also have separate expectations. The negative controls reject the 0.01 mm web and challenge the pulley audit with a double sheave of identical stock size, material and bore.

Use `--workers 2` to run two profiles concurrently if memory permits. The native check rebuilds each case and compares STEP and MJCF byte for byte. It also accepts additional directories containing `checkpoint.json`, `assembly.step` and `model.xml` for replay. See [the recorded results](../evidence/studio/parts.json).

With native MuJoCo configured, run the physical negative control separately. It disables only pin contact, updates the artifact digests and verifies that the spindle reaches its target while the passive follower stays still. Both flange sizes must time out with zero verified moves.

    cargo test --locked -p forma-service --features mujoco --test loaded_flange -- --nocapture

Add `--model /path/to/model.gguf` to the Python command to test two custom briefs before starting the catalog. In Bash, append `target/parts-test/guided/*` to the Cargo command to replay both checkpoints. For another STEP audit of the existing exports, use the original HTML and output directory with `--audit-only`.

## Turned tool carousel

Click **Try an example** with automatic motion selection or choose **Turned tool carousel · C**. **Explode** separates the WebGL instances for inspection. **Section** shows the radius and height contours through the first socket at the STEP home pose. Neither operation changes the exported solids or simulation.

> Build a mechanical rotary tool carousel. Stack these parts in order from bottom to top. Start with a flared steel pedestal 230 mm wide, 230 mm high and 114 mm thick with a recessed bearing seat. Fit a brass bushing 96 mm wide, 96 mm high and 38 mm thick in the pedestal. Fit a stepped steel spindle 104 mm wide, 104 mm high and 136 mm thick through the bushing. Mount a dished aluminum carrier 308 mm wide, 308 mm high and 58 mm thick with a ring of 8 sockets on the spindle. Fit a tapered steel tool holder 46 mm wide, 46 mm high and 86 mm thick in each socket. Index every tool in turn.

This is a constrained design family. Use five measured sentences in support order with the role words **pedestal**, **bushing**, **spindle**, **carrier** and **holder**. Width and height specify the same outside diameter. Thickness specifies axial length. Include “ring of N sockets” with an integer from 4 to 12. The local model chooses the pedestal waist, journal diameter, passage, pitch circle and holder neck from bounded options. Rust owns the rest of each turning profile, the coaxial fits and the circular pattern. One holder task produces one prototype STEP and all its assembly instances.

Rust revolves the closed meridians into shared-edge planar, cylindrical and conical STEP faces. It integrates signed disks along each segment, subtracts the blind sockets, and adds the offset holders' inertia about the C axis. An ideal drive indexes each socket to the positive X datum then unwinds. The bearing and pedestal stay fixed. The display meshes have contact disabled. Fit clearances are nominal design assumptions. The model omits retention hardware, friction, bearing loads and manufacturing tolerance verification.

Run the offline test and optional independent STEP audit with the same tools as the profiled XYC test below.

    python scripts/verify-browser-studio.py target/forma-studio.html /path/to/model.gguf target/carousel --carousel --interrupt
    python scripts/verify-profile-step.py target/carousel

The [recorded run](../evidence/studio/carousel.json) includes the interrupted task, STEP checks and tool alignment errors. The external STEP audit checks individual exports, every assembled solid, radial gaps between fitted cylinders and all pairs for overlapping volume at home.

## Coordinated inspection stages

Select **Inspection table · X / Y / C** and click **Try an example**, or enter your own measured stack. Use **XY** for translation only and **XYC** for an additional rotary table around the vertical axis. Give the layers in order, starting or ending with the bed. Each measured sentence describes a single part. The local model identifies the bed end, part names, materials, dimensions and feature tools. Rust connects adjacent layers from the bed outwards. The model does not author the servo program.

> Build a mechanical XYC inspection stage with X and Y slides and a rotary C table. Stack these parts in order from bottom to top. Start with a rounded steel bed 560 mm wide, 420 mm high and 24 mm thick with a 4 by 2 grid of obround through slots. Mount a rounded aluminum X slide 300 mm wide, 400 mm high and 28 mm thick with a 2 by 4 grid of round through holes on the bed. Mount a solid rounded steel Y slide 268 mm wide, 228 mm high and 22 mm thick on the X slide. Mount a circular brass turntable 216 mm wide, 216 mm high and 24 mm thick with a ring of 16 round through holes on the Y slide. Fit a circular nylon inspection tray 182 mm wide, 182 mm high and 16 mm thick with a ring of 12 circular pockets on the turntable. Align every pocket to the inspection point over the bed center.

### Geometry and travel

- Each layer mounts centrally on the top of its predecessor. The fixed bed carries the X slide. The X slide carries the Y slide. In XYC the next layer is the rotary table. Additional layers stay rigidly attached. The guides are ideal constraints. There is no interlayer contact response, bearing friction, backlash or motor saturation.
- For profiled XY and XYC layers write **rounded** or **circular** before the dimensions. A circular blank needs equal width and height. Rounded blanks have four tangent corner arcs. Use one pattern per part. Try “ring of 12 circular pockets”, “2 by 4 grid of round through holes” or “4 by 2 grid of obround through slots”. Rings support 3–16 tools. Slots run parallel to local Y. Frame validation rejects overlapping cuts and tools that break out of the curved boundary. The model selects from bounded cutter, depth, pitch and corner dimensions. Check the chosen dimensions in the CAD audit. Free-form splines, threads and general edge blends are outside this profile.
- For rectangular stock use phrases such as “4 by 3 grid of rectangular pockets” or “2 by 2 grid of through slots”. A grid divides the stock into equal cells, with one cut per cell and up to 16 cuts per part. The model chooses tool dimensions from one quarter, one half or three quarters of each cell span, and pocket depth from the same fractions of thickness. Inspect the actual dimensions in **CAD audit**. The journal keeps the tool and counts. The exported CAD expands each individual cut.
- Travel per side is 90 percent of the zero-pose edge clearance rounded down to whole millimetres. Rust rejects overhang, a rotary swept diameter larger than the supporting face, and moving interfaces without a positive conservative bound on overlapping material. The bound subtracts all missing parent face area from the child footprint after its through-cuts. This is a geometric test only.
- For rectangular profiles the material cells supply MuJoCo box inertias. For curved profiles Rust integrates the analytic sections, subtracts the cutters and writes explicit centre-of-mass and principal inertia values. WebGL renders the corresponding tessellation from the MuJoCo model. Guide contact remains disabled and curved contact areas are conservative lower bounds. Each linear servo uses all the mass it translates. The C servo uses the inertia of the table and its payload about the spindle. The rotary test limit is ±100°. These gains and travel margins are simulation assumptions.

### Inspection sequence

With two or more cuts in the top layer, the orange crosshair marks a fixed point over the bed centre. For each local cut centre Rust rotates the offset by the prescribed C angle and commands the negative of the resulting X and Y coordinates. The XYC test alternates +30° and −30°. XY holds orientation fixed. A point outside travel stops compilation. With fewer than two cuts, the stage performs a three-position travel exercise. Both sequences finish at home.

The verifier transforms each pocket centre using the measured MuJoCo body position and rotation matrix. It checks that the bed stays fixed, the slides inherit the correct motion, the tray follows the table and every centre lands within 0.15 mm of the inspection point. This tests simulated alignment. The machine has no optical sensor or image processing.

Run the offline acceptance test with a fresh output directory. The test reloads while authoring the final tray, verifies that the four completed STEP files and the source journal remain unchanged and runs the finished simulation again without selecting a model.

    python scripts/verify-browser-studio.py target/forma-studio.html /path/to/model.gguf target/xyc-test --interrupt --xyc

To include a finished machine in a separate standalone distribution, pass the saved checkpoint as the second build argument. Open the result and click **Run saved machine**. The browser verifies the saved decisions and STEP bytes and simulates from home. No model is required for this button. The included checkpoint contains the brief, part data and model file name. Share only projects you intend to disclose.

    bash scripts/build-studio.sh target/inspection.html target/xyc-test/checkpoint.json

### Independent STEP checks

Each layer exports a manifold solid with shared oriented edges. Curved faces use circular edges and cylindrical surfaces. The separate AP214 assembly contains the positioned solids in one representation, without motion constraints. Studio stores the joints in MJCF. The browser uses Rust to write the STEP files and check their hashes.

Run this optional external check after the profiled XYC test. It reads the original assembly and each component using Open Cascade, checks exchange diagnostics, solid counts, exact B-rep validity and shell closure, then compares volumes, centroids and inertia tensors with the physics model. It writes the component files and a validation report into the test directory. No OCCT installation is needed to build or open the browser app.

    python -m pip install cadquery-ocp==7.8.1.1.post1
    python scripts/verify-profile-step.py target/xyc-test

See the [profiled run and STEP audit](../evidence/studio/profiles.json). Use the verifier's `--rectangular` switch to reproduce the [original rectangular XYC results](../evidence/studio/xyc.json).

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

The local model proposes a test type, domains, context, decomposition, dimensions, cuts and face mates. Rust validates the guided answers, solves placements, generates STEP solids and replays the decisions to check every STEP file before compiling physics from the same material geometry. The browser renders the resulting simulated bodies. Rust/WASM owns the clock, targets, dwell checks and receipts.

- Rectangular stock supports rectangular pockets and through-cuts. XY and XYC stacks also accept rounded plates and circular blanks with round or obround cuts. Nominal densities cover steel, aluminum, brass and nylon.
- Linear and index tests have one fixed base, one centered top mount and an ideal X slide or vertical hinge. Further descendants move rigidly with the carriage. Base contact is disabled for the ideal guide. The exposed stroke uses the home clearance. Rotary tests use prescribed angles. The position servo uses moving mass or inertia.
- Rigid inspection rotates the entire assembly on an external fixture. General linkage synthesis, bearing friction, drive sizing, production tolerances and GD&T verification are outside this release. A completed run verifies the simulated targets and dwells only.

In the service-backed edition every project has a local directory. The guided run and feature stages record attempts before inference and retry the active task up to four attempts. Closing a tab leaves a native build running. If the service stops, restart it with the same workspace, reopen the project and choose **Resume build**. Accepted files are reused after verification. After exhaustion use **Edit as new design**. A completed project reopens with a fresh simulation from the home pose. Download **Run JSON** to keep the current observations and action receipts.

## Reproduce the service-backed tests

Use a fresh output directory per test. Start Studio once to build the dependencies and leave the local model running. The Python driver starts an isolated Studio service on an ephemeral port. Set CHROMIUM to a local executable to use an existing installation.

    python -m pip install playwright
    python -m playwright install chromium
    python scripts/verify-studio.py target/studio-linear
    python scripts/verify-studio.py target/studio-index --case index

With a native MuJoCo build, add --native /path/to/forma-service to compare each measured position to native execution. See [the browser runtime](browser-runtime.md) and [the recorded test results](../evidence/studio/results.json). Each test submits plain text from a blank tab, checks the generated parts and downloaded STEP hash, examines the fixed and moving body transforms, resets and reruns the task, then starts a blank project. The test requires a real model and uses no canned model responses.

To exercise recovery, terminate the Studio process during the second feature request after the first STEP file appears. Restart with the same workspace. Resume in the browser and compare the source journal, first STEP modification time and feature history before and after. Only the interrupted feature should appear twice.

## Brushless motor

The [EC 45 motor lab](ec45.md) tests a three-phase brushless motor through startup, rated load, stall and recovery, with offline CAD and STEP export.

## Commercial pump reconstruction

The [PR4 browser lab](pr4.md) builds a real catalog pump from its installation drawing and checks the exported STEP against the nominal interfaces.

## Radial cam stress test

The offline radial lab is a deterministic workload for Studio's CAD, viewer and execution paths.
One powered shaft turns through 360° and back. Each eccentric cam drives 12 passive spring-return
followers. There are 1–8 banks, with 150° of phase between adjacent banks. The maximum case has
305 STEP solids, 97 moving degrees of freedom and one actuator. A fixed generator keeps model
inference and prompt variability out of the measurements.

```sh
# Use the Studio setup above for the pinned browser dependencies and license texts.
bash scripts/build-studio.sh
node bindings/studio/radial/build.mjs
# Open target/forma-radial.html directly with WebGL 2. No network or native service is needed.
```

**Continuous** starts automatically with one bank at 60 RPM. Select the bank count,
starting condition and **Start new run** to replace that simulation. **Single cycle**
runs the original two-move experiment. **Benchmark** always measures that finite task.

### Continuous operation

- Each cycle turns the shaft forward one revolution and reverses to home. Both strokes
  must satisfy the usual contact, dwell and motion checks. The Rust scheduler starts the
  next stroke without resetting physics or retaining a list of past samples or receipts.
- **Target RPM** changes the commanded ramp at the next reversal. **Time scale** sets
  the pacing target from ¼× to 8× independently. **Shaft speed** is measured angular
  speed, while **Live speed** reports accepted simulation time per wall second. If the
  device falls behind, physics slows down without skipping ticks. A background tab
  may be throttled by the browser.
- **Inject fault** applies a persistent preload, collision-mask or torque change to a
  nominal machine during operation or pause. One fault per run. Stop and rebuild to
  clear it. Faulted or stopped runs cannot resume. **Pause** keeps the same state and
  **+1 tick** advances exactly one millisecond while paused.
- **Pause & save** downloads a JSON checkpoint. To resume in a fresh offline tab, open
  the same HTML, select **Open checkpoint**, choose the JSON, then press **Resume**.
  The checkpoint includes the model pin, integration vector, dwell cursor, pending rate,
  injected fault and cumulative measurements. Loading rebuilds the validated machine,
  measures the restored contacts, reinstalls the solver warm start and stays paused.
  This is a radial lab save format for MuJoCo 4.1.0. The checksum detects accidental
  damage and is not a signature. Only load files from trusted sources.
- **Results JSON** exports diagnostics. It cannot restore a run. **Export STEP** saves
  the assembled home pose. Drag to orbit and scroll to zoom.

See [the endurance measurements](../evidence/studio/radial-continuous.json).
Run the following after building the lab. The last command uses the live viewport
for at least ten minutes. Use a fresh output directory for each run.

```sh
node scripts/test-radial-cycles.mjs
python scripts/verify-radial-continuous.py target/forma-radial.html target/continuous-test
python scripts/verify-radial-continuous.py target/forma-radial.html target/continuous-long --seconds 600
```

### Finite benchmark

Choose **Single cycle** and **Start new run** for one forward and return sequence. Drag to orbit, scroll to zoom and select a cell to
highlight its ram and shoe. Each row represents one bank. Orange identifies a follower whose gap exceeded the limit. **Export STEP** saves the assembled home pose.
**Benchmark** suppresses rendering during measurement, runs two cycles, then replays the actual
actuator commands in an isolated instance of the same MuJoCo WASM engine.
**Results JSON** includes the measured stroke, peak load, gap, first gap tick and gap duration
in ticks for every station. Ramp is commanded degrees per second, not measured shaft speed.

### Checking motion throughout the move

Rust checks measured motion on **every 1 ms physics sample**, including samples inside a
single advance call, before accepting feedback. New packages can declare the following
configuration-pinned limits. Existing packages without this field retain their prior behavior.

```json
{
  "motion_limits": {
    "enforce_axis_bounds": true,
    "projections": [
      {"body":"ram_0","reference":"wheel_0","direction":[1,0,0],
       "minimum_mm":47.65,"maximum_mm":48.10}
    ]
  }
}
```

The axis check uses the declared minimum and maximum in axis units. Each projection takes
the dot product of the measured difference between body origins in mm and a fixed world
unit vector. Each follower has its own projection along its slide. The cam radius is 48 mm.
The rig permits up to 0.35 mm contact compliance and 0.10 mm separation. These are numerical
test thresholds. The first bad sample stops the move. The fault diagnostic records its time
and reason while authoritative feedback stays on the last valid tick. The viewport and
independent monitor can show the rejected sample for inspection. A fault needs a new run.

For a one-bank 360°/s test the following faults are reproducible on both hosts.

| Case | First rejected tick | Measured violation |
| --- | ---: | --- |
| Disabled first contact | 2 | The shoe enters the cam by 0.665 mm |
| Weak first return spring | 363 | The gap reaches 0.1044 mm |
| Torque reduced to 0.025 N·m | 3996 | Shaft reaches 361.0277° |

The separate completion gate still requires shaft position within 0.2° and every contact
carrying at least 0.1 N for 80 ms, with a 5 s timeout per move. The independent recorder
checks at least 9.8 mm travel and compares the measured position against
48 mm + 5 mm × cos(shaft angle − station phase). This reference never drives the mechanism.
A sampling interval cannot reveal excursions that begin and end between samples.

### Browser transport and rendering

The shared browser adapter sends typed controls and packs feedback into reusable
Float64Array buffers for live execution and scratch physics. The layout has time, fault
code, axis positions, four values per limited joint, dense observations and sparse
contact slot/value pairs. Names are registered once and contacts absent on the next
step are removed. Rust copies the packet before validating it. Startup, checkpoints,
snapshots and legacy low-level callbacks retain JSON compatibility.

Studio groups instances sharing a mesh, local transform and detail level into one
instanced draw per pass. A full 96-sector lathe surface can use 12, 24 or 48 sectors
when its projected chord error stays below 0.75 pixels. Selection restores full detail.
Irregular cuts stay at full detail. The viewer never changes STEP solids or physics.

### Reproduce the comparison

Use a release build with the native MuJoCo setup, Python Playwright and Chromium. Optionally set
`CHROMIUM` to the browser executable. Use a fresh output directory. Only independent STEP QA
needs cadquery-ocp. No Open Cascade code is linked to the generator or the browser.

```sh
cargo build --release --locked -p forma-core --example radial
cargo build --release --locked -p forma-service --features mujoco
node scripts/test-feedback-buffer.mjs
python scripts/verify-radial.py target/rc12
python scripts/verify-radial-render.py target/forma-radial.html target/rc12-render
python scripts/verify-radial-step.py target/rc12/8-360-nominal
# Generate a single custom case in a new directory
target/release/examples/radial target/radial-demo 3 720 weak
target/release/forma-service execute target/radial-demo/machine-package.json target/radial-demo/task.json
```

The verifier compares STEP SHA-256, terminal status, tick count, shaft and every final slide
position across native Rust and offline Chromium. It checks final slide and shaft positions
against physics replay as well. Faults compare both the rejected tick and the last accepted state. Timings are observations, never pass thresholds. See
[typed-buffer measurements](../evidence/studio/radial-motion.json) and the
[earlier JSON baseline](../evidence/studio/radial.json).

- `cadMs` times the WASM generator including tessellation, STEP, MJCF and pins.
  `setupMs` covers loading the engine, verification and opening the machine.
- `audited.ms` includes the per-tick inspection. `baseline.ms` measures the same runtime
  without the inspection, with lightweight timers enabled. Both time advance calls only.
  Snapshot time is separate. Benchmark advances in chunks of up to 100 ms, live view uses 16 ms.
- Within baseline, `engineMs` includes control decoding, stepping and forward dynamics.
  `feedbackMs` includes collecting measurements and packing the buffer. `feedbackBytes` sums
  the numeric packet sizes across ticks. It excludes slot registration, controls and snapshots.
  Remaining time includes transfer, Rust decoding, checks and scheduling.
- `replayMs` covers applying the recorded controls and calling step and forward on the same
  MJCF. This separate timing excludes all task and diagnostic work. `nativeWallMs` comes from
  the service's execution report. The two hosts have different measurement boundaries.

The CAD is nominal. The test uses ideal slides, lumped springs, frictionless contacts and
rigid attachments. The sphere used for each cam has the same radial support as its cylinder
against the constrained centered shoe. Collision masks isolate banks. Only cam-to-shoe
contacts are active. The STEP audit checks closed solids, volume, center of mass, rotated
inertia and home-position interference using bounding boxes and exact boolean intersections.
It does not certify moving clearances, wear, strength or manufacturing tolerances.
