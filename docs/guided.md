# Guided projects with a local model

The [#166](https://github.com/Mapped-Assembly/FormaRust/issues/166) runner uses Rust for domain selection checks, task scheduling, validation and recovery. It calls a local OpenAI-compatible model over loopback with curl. Python is only needed for test tooling.

## Start from prose

With the local model below running, pass a project brief directly to the same CLI. New jobs use v4. Existing v1, v2 and v3 journals resume with their original task definitions. Use `guided plan-only FILE BRIEF [ATTEMPTS]` for the earlier v3 prose workflow that leaves underspecified parts unresolved.

```bash
cargo build --locked -p forma-service
target/debug/forma-service guided start stand.json "$(cat evidence/guided-decomposition/brief.txt)" 2
target/debug/forma-service guided run stand.json 18082 qwen-local 90
target/debug/forma-service guided show stand.json
```

The [display stand brief](../evidence/guided-decomposition/brief.txt) is prose. It supplies the design requirements without task IDs, a component list or a dependency file. After domain selection and context, the model proposes parts and direct mounts in a separate `decompose/mechanical` action. A mount points from a supporting `parent_id` to the `supported_id` that must wait for it. Rust validates the entire graph before accepting any of it. Duplicate IDs, duplicate edges, missing endpoints, self-links and cycles spend an attempt on decomposition alone.

A component becomes eligible when all its supports have been accepted, even if the model listed it first. Each component has its own attempt budget. Rust records the graph in `decomposition`, prerequisites in `tasks[].depends_on` and incomplete work in `blocked` and `result.unresolved`. A finished checkpoint can describe a partial concept with missing inputs.

- **Concept brief.** When no millimetre measurements are recognized, the model proposes up to eight parts with purposes and up to sixteen mounts. Rust requests missing specifications separately for each eligible part. Unattributed numeric requirements can block a proposal.
- **Dimensioned brief.** Give each part a sentence with a material and three measures such as “a steel base 120 mm wide, 80 mm high and 8 mm thick”. The model selects a source sentence for each part. Rust matches material text, extracts the named millimetre axes from the source, and rejects reuse or omission of complete dimensioned sentences. The graph allows up to sixteen parts and thirty-two mounts. The 512-token model output limit can constrain large briefs sooner.
- **Validation boundary.** The model can misclassify scope or propose a plausible but incorrect mount. Check the selected domains, context and graph. The raw model replies remain in the journal. The mechanical plan filters out unquoted constraints and replaces missing lists with unknown. Structural checks cannot establish design intent, load capacity, physical fit or completeness. Geometry authoring currently covers rectangular mechanical envelopes.

### Refine a concept without supplying parts

```bash
target/debug/forma-service guided start phone.json 'Design a passive mechanical stand to hold a phone upright on a desk.' 2
target/debug/forma-service guided run phone.json 18082 qwen-local 90
```

In the [fresh local run](../evidence/guided-refinement/fresh.json), Qwen decomposed the stand into a base supporting a phone holder. It proposed a 100 × 100 × 5 mm aluminum-alloy envelope for each part and a 100 mm mounting contact. The model also flagged motion for this passive stand. Review the selected scope and assumptions before using the output.

Each underspecified part gets a `refine_specification` task. The prompt includes the brief, known fields and the accepted dimensions and material of each direct support. The response schema excludes fixed fields. For example, “a steel base 86 mm wide” can leave just height and thickness for the model to size. Use a separate sentence per dimensioned part or explicit component declarations. Pure prose without measurements has no per-part source mapping, so material preferences in that prose can be missed. Use `Component base: steel.` to fix the material alone.

Rust checks positive millimetre values, representable envelope volume, material and rationale text, and whether the proposed contact width fits the part and every support. It records `fixed`, `proposed`, `model_rationale` and `checks` under `assumptions` by part ID. A completed job can produce a provisional MechanicalIR artifact with `requires_review` on every proposal and an overall engineering status of `partial`. These envelopes are inputs for subsequent design work. They do not establish stability, usable contact geometry, payload clearance or material suitability. Use the separate [STEP exporter](#generate-step-solids-from-accepted-specifications) to build the solids.

To continue a compatible, completed [v3 concept](../evidence/guided-decomposition/concept.json) without paying for selection, context or decomposition again, create a separate checkpoint. Rust verifies the saved history and replays it against v4 before writing the new file. The source stays unchanged.

```bash
target/debug/forma-service guided refine proposed.json evidence/guided-decomposition/concept.json
target/debug/forma-service guided run proposed.json 18082 qwen-local 90
```

### Retry a failed proposal

```bash
python3 tests/test_guided_refinement.py
FORMA_TEST_LLAMA_PORT=18082 FORMA_TEST_EVIDENCE=target/live-refinement \
  python3 tests/test_guided_refinement.py
```

The first run uses fixtures. The second forwards requests to the local model. The test proxy replaced a valid 100 mm contact with 999 mm and stopped the CLI after the [rejection](../evidence/guided-refinement/failed.json). The [request log](../evidence/guided-refinement/requests.json) shows one base request and two holder requests across processes. The retry used the same action ID, a new submission ID and the 100 mm limit from Rust. The [restored job](../evidence/guided-refinement/restored.json) kept the base unchanged. Running it again made zero calls.

After the WASM build below, replay the failed proposal in offline Chromium with the recorded answer.

```bash
node scripts/html/guided.mjs evidence/guided-refinement/failed.json target/guided/proposal.html
python3 scripts/html/verify_guided.py target/guided/proposal.html --refine
```

### Reproduce the isolated retry

```bash
cargo test --locked -p forma-core --test guided_registry
python3 tests/test_guided_assembly.py AssemblyTest.test_prose_retry
FORMA_TEST_LLAMA_PORT=18082 FORMA_TEST_EVIDENCE=target/live \
  python3 tests/test_guided_assembly.py AssemblyTest.test_prose_retry
```

The first Python run uses fixtures. The second sends all seven requests to Qwen through a loopback test proxy and writes evidence to `target/live/prose`. The proxy changed the aluminum post's correct 10 mm thickness to 999 mm before Rust received it. The CLI saved the [rejection](../evidence/guided-decomposition/failed.json) and exited after five calls. A fresh process retried just the post, then authored the sign. The [raw replies](../evidence/guided-decomposition/requests.json) and [restored journal](../evidence/guided-decomposition/restored.json) show one selection, one context, one decomposition, one base, two post attempts and one sign. The accepted graph and earlier answers were unchanged. Another restart issued zero calls.

The original selector sometimes returned one reason per part. The local adapter now asks for project-level scope and groups multiple explanations per domain before Rust checks exact reason coverage. On a validation retry, the model lists each requested capability together with its reason. Rust expands omitted capabilities to false and validates the resulting decision again. Small models can still exhaust their retry budget.

After the WASM build at the end of this page, verify the same checkpoint in offline Chromium with the recorded answers.

```bash
node scripts/html/guided.mjs evidence/guided-decomposition/failed.json target/guided/stand.html
python3 scripts/html/verify_guided.py target/guided/stand.html --prose
```

## Run an explicitly declared assembly

Start llama.cpp with a downloaded model. The [recorded run](../evidence/guided-assembly/requests.json) used build 13574 (f9e6c2572) on CPU with [Qwen2.5 1.5B Instruct Q4_K_M](https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF/tree/91cad51170dc346986eccefdc2dd33a9da36ead9), GGUF SHA-256 `6a1a2eb6d15622bf3c96857206351ba97e1af16c30d7a74ee38970e434e9407e`.

```bash
llama-server --host 127.0.0.1 --port 18082 -a qwen-local -c 4096 -t 4 -np 1 \
  -m qwen2.5-1.5b-instruct-q4_k_m.gguf
```

In a second terminal, start a fresh job with two attempts per task. Repeat the run command to resume after interruption.

```bash
cargo build --locked -p forma-service
target/debug/forma-service guided start kit.json "$(cat evidence/guided-assembly/brief.txt)" 2
target/debug/forma-service guided run kit.json 18082 qwen-local 90
target/debug/forma-service guided show kit.json
```

The [brief](../evidence/guided-assembly/brief.txt) declares one rectangular component per line. The optional `on` clause names its support. Use unique IDs, a material followed by a period and explicit millimetres.

```text
Component base: steel. Width: 100 mm. Height: 80 mm. Thickness: 8 mm.
Component spacer on base: aluminum. Width: 60 mm. Height: 40 mm. Thickness: 12 mm.
```

Rust rejects missing supports and cycles before inference. The model selects the scope, supplies domain context and answers each component separately. Rust retains the declared geometry even when the model summarizes only the first part. It checks each material and axis before composing the accepted parts into MechanicalIR. A completed run can still have a partial engineering result. Fit, strength and simulation remain unverified.

## Generate STEP solids from accepted specifications

Run the Rust exporter on a completed mechanical job. You can use the [recorded local Qwen run](../evidence/guided-cad/source.json) with the model server off, or replace its path with `stand.json` from the first example.

```bash
cargo build --locked -p forma-service
target/debug/forma-service guided cad evidence/guided-cad/source.json target/stand-cad
```

Rust verifies and replays the source journal in memory. It reads the accepted component answers, including fixed fields and any provisional values. Partial jobs with missing component inputs cannot be exported. The source file and inference attempt budgets stay unchanged. The CAD stage needs no Python, model calls or external CAD kernel.

Each component becomes a separate STEP solid in millimetres. Width, height and thickness map to X, Y and Z, starting at the local origin. The current profile extrudes a rectangle with six planar faces sharing twelve straight edges. Mounts determine build order. They do not supply an assembly pose, hole pattern or fastener design. Material and provisional assumptions stay in [cad.json](../evidence/guided-cad/cad.json). Review these before detailed design.

| Local Qwen output | Dimensions (mm) | Volume (mm³) | Export attempts in recovery test |
| --- | --- | ---: | ---: |
| [Steel base](../evidence/guided-cad/001-base.step) | 120 × 80 × 8 | 76,800 | 1 |
| [Aluminum post](../evidence/guided-cad/002-aluminum_post.step) | 30 × 90 × 10 | 27,000 | 2 |
| [Brass sign](../evidence/guided-cad/003-brass_sign.step) | 100 × 50 × 3 | 15,000 | 1 |

Rust checks corner coordinates, outward planar faces, opposite edge uses, closed topology, extents and signed volume. It rejects edges below 0.000001 mm. It writes each validated solid atomically and reads it back to check the SHA-256 digest. The exchange header uses a constant timestamp so repeated exports match byte for byte. Passing these checks does not establish stability, fit, strength or manufacturability.

### Resume or repair an export

Repeat the same command with the same directory. An optional final positive integer limits how many parts the invocation can generate. For example, run one part at a time, then finish all remaining work.

```bash
target/debug/forma-service guided cad evidence/guided-cad/source.json target/partial-cad 1
target/debug/forma-service guided cad evidence/guided-cad/source.json target/partial-cad
```

The output directory belongs to one source journal. Keep edits elsewhere. The exporter checks all saved digests on resume and regenerates missing or modified tracked files. A failure stops the invocation and records the affected task. Fix the cause and repeat the command to retry. A different source requires a fresh directory. A failed deterministic geometry check requires corrected input.

In the [recorded failure](../evidence/guided-cad/failed.json), a directory blocked the post output. The [dispatch log](../evidence/guided-cad/dispatches.json) shows one list per process. Only the post retried after the obstruction was removed. The sign waited until the post passed, and reopening the completed job did no work. A second test substitutes the base file for the post and verifies that only the post is repaired.

```bash
cargo test --locked -p forma-core guided::cad --lib
python3 tests/test_guided_cad.py -v
```

With the optional OCP bindings installed, the independent import test uses Open Cascade to check one valid solid per file, bounds and volume against the original MechanicalIR. This was run with OCP 7.8.1.1 on all three display stand parts and both [provisional phone stand parts](../evidence/guided-refinement/fresh.json). Without OCP only the import test is skipped.

## Solve branching assemblies with face constraints

The `constraints` profile positions prismatic components in a shared coordinate system. Start the loopback model described above. The [instrument housing brief](../evidence/guided-constraints/brief.txt) specifies outer dimensions, materials, feature types and attachment faces. It contains no world coordinates or task IDs.

```bash
cargo build --locked -p forma-service
target/debug/forma-service guided start housing.json "$(cat evidence/guided-constraints/brief.txt)" 4
target/debug/forma-service guided run housing.json 18082 qwen-local 90
target/debug/forma-service guided assemble constraints housing.json target/housing 18082 qwen-local
```

Use the port of your local server in both commands. To skip the first two guided commands, substitute [source.json](../evidence/guided-constraints/source.json) for `housing.json` in the last command. Use a dedicated output directory. Repeat the last command to resume. An optional final integer limits model calls in the current process.

The recorded run used Qwen2.5 1.5B Instruct Q4_K_M on CPU. Qwen identified a base with three direct children and proposed the feature and face parameters for each one. For unspecified cuts Rust suggested half the stock width and height, and one quarter of the thickness for a pocket. The model used those suggestions. The [combined STEP file](../evidence/guided-constraints/assembly.step) contains four separate solids. The [checkpoint](../evidence/guided-constraints/frame.json) preserves the accepted features, placements and validation results. To change the design, start a new job. Editing the checkpoint invalidates replay.

| Part | Feature (mm) | Local +Z in world coordinates | Contact with base (mm²) | Feature attempts |
| --- | --- | --- | ---: | ---: |
| [Base](../evidence/guided-constraints/001-base.step) | Solid | +Z | Root | 1 |
| [Lid](../evidence/guided-constraints/002-lid.step) | 45 × 35 pocket, 1.25 deep | +Z | 6,300 | 1 |
| [Panel](../evidence/guided-constraints/003-panel.step) | 20 × 25 through opening | +X | 1,500 | 2 |
| [Cover](../evidence/guided-constraints/004-cover.step) | 35 × 20 pocket, 1.5 deep | −Y | 2,800 | 1 |

### Features and mates

- A proposal supplies `features` and a `mates` object keyed by every declared direct support. Rust rejects unknown keys and any missing or extra support. The single root has an empty mate set.
- Up to five separate interior rectangular cuts start on the local +Z face. Each has `kind` (`through` or `pocket`), `width_mm`, `height_mm` and optional `offset_mm` from the face center in local XY. Only a pocket takes `depth_mm`. It must leave a floor. All cuts must leave material at the edges.
- A mate specifies `parent_face`, optional `child_face` (default bottom), optional `offset_mm` from the parent face center and optional `roll_deg` (signed degrees about the outward parent normal). The model receives only `roll_deg` for rotation. Rust still accepts legacy `quarter_turns` (0–3) on input and rejects a mate containing both fields, even when both are zero. The local faces are right/left (±X), back/front (±Y) and top/bottom (±Z). The first offset axis follows local +X except on left/right faces where it follows +Y. The second is the outward normal crossed with the first. For exterior openings the default leaves the cut facing away from its support.
- Rust aligns opposed face normals, solves the anchor translation and tries allowed rotations about the normal. Poses compose through the parent axes. The chosen rotation must satisfy every support at once. Material remaining after cuts determines actual contact and collision checks against all placed components. Coordinates and signed volume are checked before acceptance.

For example, `{"mates":{"base":{"parent_face":"right","roll_deg":-10.25}},"features":[]}` mounts solid stock on the right side of the base. Rust converts the face anchors and directions into Workbench revolute constraints on one pending child with grounded supports. A roll drives that coordinate. Other supports can determine it without a drive. The graph fit uses continuous rotations. Material tests clip actual face patches and check oriented cells on separating axes.

The solver keeps accepted parts fixed. For a remaining free twist on rectangular stock it tries the legacy quarter turns first, then bisects angular intervals up to 256 total candidates. This bounded clearance search can miss narrow gaps. Specify a roll to test any particular angle directly. Profiled stage interfaces still require unturned top mates. Guided placement alone does not establish joint motion. See the [assembly acceptance cases](../fixtures/assembly180/README.md).

Review the inferred scope and cut sizes. In this run the domain selector retried once and still classified assembly motion as mechanical motion. Contact confirms geometry only. Strength and manufacturability remain unverified.

### Retry one branch

```bash
cargo test --locked -p forma-core --lib guided::cad::constraints
python3 tests/test_guided_constraints.py -v
FORMA_TEST_LLAMA_PORT=18082 FORMA_CONSTRAINT_EVIDENCE=target/live-constraints \
  python3 tests/test_guided_constraints.py ConstraintTest.test_branch_retry
```

The live test uses the pinned source journal by default. To test the full brief
with fresh model responses, run the following with the local server above and
a new output directory. Set `FORMA_CONSTRAINT_SOURCE` to the new guided journal
so the recovery test exercises the same design.

```bash
out=target/housing-live
mkdir -p "$out"
target/debug/forma-service guided start "$out/source.json" "$(cat evidence/guided-constraints/brief.txt)" 4
target/debug/forma-service guided run "$out/source.json" 18082 qwen-local 90
FORMA_TEST_LLAMA_PORT=18082 FORMA_CONSTRAINT_SOURCE="$out/source.json" \
  FORMA_CONSTRAINT_EVIDENCE="$out" python3 tests/test_guided_constraints.py ConstraintTest.test_branch_retry
```

The [#175 recovery runs](../evidence/guided-constraints/rotation175.json)
used the pinned Qwen model with the original brief and a second fresh brief
changing only the aluminum base width from 100 to 110 mm. Both runs retried
only the panel after the injected fault. To repeat the motion check for each
output directory, use the MuJoCo-enabled service and browser build from
the execution workflow and run the following command.

```bash
python3 scripts/html/verify_cad.py "$out/proof" --source "$out/source.json" --parts "$out"
```

The extra 48,000 mm³ added 129.6 g. At 20 ms, adding 0.1 N·m changed yaw
by 0.359962° on the original housing and 0.298858° on the wider one.
The rotary fixture scales controller gains with inertia. Each offline browser
handoff returned to native at tick 1462 and finished at tick 2814 with the
same receipts and feedback as its uninterrupted native control.

The [test proxy](../tests/test_guided_constraints.py) changes only the panel's first mate offset to 999 mm, leaving the [raw response](../evidence/guided-constraints/requests.json) available for inspection. Rust [rejects the missing contact](../evidence/guided-constraints/failed.json). A fresh process requests just the panel with the failure reason. The already accepted lid and base retain their STEP files. The [dispatch log](../evidence/guided-constraints/dispatches.json) also shows the subsequent cover and the final idle restart. Deleting one export triggers a local repair without inference.

The default Python test replays the captured replies and compares STEP bytes. With optional OCP bindings it imports the parts and combined file, checks volumes and feature locations, and fuses each pair independently to measure contact area and detect interpenetration.

### Manually resize a saved face-mated assembly

Use a completed inspection assembly and a **new** output directory. The
following commands use the saved 100 mm Qwen run from #323. Its exported
parts and assembly match the existing STEP fixtures byte for byte.

```bash
bin=target/debug/forma-service
cad=evidence/guided-constraints
mkdir -p target/saved175
cp "$cad"/saved175/{source,frame}.json "$cad"/*.step target/saved175/
"$bin" guided resize target/saved175/source.json target/saved175 target/wider175 base width 110
"$bin" guided physics target/wider175/source.json target/wider175 target/machine175
"$bin" execute target/machine175/machine-package.json target/machine175/task.json
```

Choose a component ID and a local stock dimension (`width`, `height` or
`thickness`, in mm). The source still describes the original brief. The
new `frame.json` records the parent frame digest and ordered edits separately
from the original model attempts. Keep the frame and STEP files with the
source. To edit again, use the new directory and its source as inputs.
To roll back, open the parent directory. No model server is needed.

Rust verifies all input STEP files, replays the feature and mate decisions
with the changed stock, then reopens the staged export and checks its
physics package before publishing. A pocket that no longer fits or a lost
contact can invalidate the edit. The operation does not redesign cuts or
ask the model to repair them.

With the native and browser builds from the execution workflow, run
`python scripts/html/verify_resize.py target/resize175` to compare both
revisions through offline browser checkpoints and native completion.
Add `--step` in the independent OCP comparison environment to integrate
the exported solids. See the [measured results](../evidence/guided-constraints/resize175.json).

## Assemble plates with aligned through-windows

Use the `window-stack` profile for two or more rectangular plates in a single support chain. Start the loopback model described above. The [display-frame brief](../evidence/guided-frame/brief.txt) supplies the outside dimensions and materials. Qwen proposes the parts, supports and common window size. Rust computes the placements, cuts each opening and writes [assembly.step](../evidence/guided-frame/assembly.step) as a multi-solid STEP file.

```bash
cargo build --locked -p forma-service
target/debug/forma-service guided start display.json "$(cat evidence/guided-frame/brief.txt)" 2
target/debug/forma-service guided run display.json 18082 qwen-local 90
target/debug/forma-service guided assemble window-stack display.json target/display 18082 qwen-local
```

You can also pass the recorded [source.json](../evidence/guided-frame/source.json) to the last command. Use a dedicated output directory. Add a positive integer after the model name to limit inference calls for this invocation. Repeat the command to resume. Each feature task gets the source job's per-task attempt budget. Interruption during inference spends one attempt. The source stays unchanged.

| Plate in world coordinates | Origin XYZ (mm) | Contact with support (mm²) | Net volume (mm³) |
| --- | --- | ---: | ---: |
| [Aluminum base](../evidence/guided-frame/001-base.step) | 0, 0, 0 | Root | 23,496 |
| [Nylon spacer](../evidence/guided-frame/002-spacer.step) | 5, 5, 6 | 2,016 | 16,128 |
| [Steel cover](../evidence/guided-frame/003-cover.step) | 10, 10, 14 | 316 | 948 |

The profile centers the plates on the base in XY and mates each lower face to the previous upper face in Z. Rust checks a minimum 1 mm rim across the entire stack, identical window dimensions, axis alignment, gaps, penetration and positive contact area after subtracting the opening. It also checks shared edge orientation and signed volume. The combined file reuses the accepted STEP bodies. The [checkpoint](../evidence/guided-frame/frame.json) retains dimensions, materials, supports, feature attempts, file hashes and placements. Missing or damaged tracked solids can be repaired without calling the model.

The 1 mm rim is a geometric assumption. Qwen chose the maximum permitted window, 98 × 58 mm, leaving exactly that rim on the cover. Check the opening, stiffness and fastening requirements before manufacture. The earlier domain selector retried once after requesting wiring without a reason and still marked mechanical motion on this static example. Inspect the graph and scope before assembly. The profile assumes a centered cut through each plate and a common orientation. It does not solve arbitrary joints, rotations, branches or fasteners.

### Reproduce the spacer failure

```bash
python3 tests/test_guided_frame.py -v
FORMA_TEST_LLAMA_PORT=18082 FORMA_FRAME_EVIDENCE=target/live-frame \
  python3 tests/test_guided_frame.py FrameTest.test_interface_retry
```

The first command replays recorded answers and compares all STEP bytes. With OCP installed it independently imports the three part files and the combined file, checks bounds and volume, and probes both sides of the window walls. The second command forwards each feature request to the local model. A test proxy changed the first spacer reply from 98 to 97 mm wide. This opening fits inside the spacer but fails the [interface check](../evidence/guided-frame/failed.json). The next process received the mismatch and retried only the spacer. The cover waited until that interface passed. Reopening dispatched no work. See the [raw replies](../evidence/guided-frame/requests.json) and [per-process log](../evidence/guided-frame/dispatches.json).

## Check domain selection

The [catalog](../crates/forma-core/src/guided/domains.json) preserves registration order from [OpenForma](https://github.com/Mapped-Assembly/OpenForma/tree/40f5c6b0c957fb008830620c356f3dcd73faa2c0/forma_core/domains). It includes eight native providers and the unavailable space provider. Rust plans across the registry and gathers available domain contexts. Local artifact authoring currently covers mechanical components. The journal lists unsupported work under `blocked`.

```bash
target/debug/forma-service guided catalog
echo '{"project":{"product_id":"kit","brief":"Design the mounting geometry."}}' | target/debug/forma-service guided plan
```

Submit the same project plus a top-level `decision` matching the returned schema to `guided plan`. Supply the request and registry digests, six explicit booleans, any additional domains and one reason per selected domain. Required dependencies enter the plan automatically. Missing inputs and unavailable providers remain visible. For small models, the CLI converts additional domain switches and reason pairs to the canonical decision before validation.

With the pinned OpenForma checkout and its Python dependencies available, run the comparison from the FormaRust root.

```bash
PYTHONPATH=/path/to/OpenForma python3 scripts/check-guided-selection.py
```

The comparison checks the catalog, request and registry digests, and 148 full plans across empty and complete contexts. It covers every flag combination, each domain explicitly and all domains together. It also checks the four-part housing, four three-part assemblies and both phone-stand artifacts with OpenForma's validator, including their mounting relationships. Malformed context diagnostics can differ from Python.

## Reproduce a failed task across processes

```bash
cargo test --locked -p forma-core --test guided_registry
python3 tests/test_guided_assembly.py
FORMA_TEST_LLAMA_PORT=18082 FORMA_TEST_EVIDENCE=target/live-assembly python3 tests/test_guided_assembly.py
```

The first Python command uses fixtures. The last forwards every request to the local model. A test proxy records the original spacer answer and changes its thickness from 12 to 999 mm. Rust rejects it and saves the [failed turn](../evidence/guided-assembly/failed.json). The first process exits after four calls. A new process retries the spacer with the validation finding, then requests the cap.

| Task | Model calls |
| --- | ---: |
| Select domains | 1 |
| Mechanical context | 1 |
| Steel base | 1 |
| Aluminum spacer | 2 |
| Brass cap | 1 |

Only the spacer reused an action ID, with a new submission ID and its own retry budget. The first three accepted tasks were unchanged. Reopening the [completed journal](../evidence/guided-assembly/restored.json) made zero requests. Other models can require additional corrections.

To check the same recovery offline after the WASM build described below, replay the remaining answers manually in Chromium with networking disabled.

```bash
node scripts/html/guided.mjs evidence/guided-assembly/failed.json target/guided/kit.html
python3 scripts/html/verify_guided.py target/guided/kit.html --assembly
```

## Reproduce the legacy single-part example

Existing v1 journals still resume with `guided run`. Use `start-v1` to reproduce the original test.
Use a recent curl and an OpenAI-compatible local server that supports JSON schema output.
The recorded run used llama.cpp build 13574 (f9e6c2572), CPU, and
[Qwen2.5 0.5B Instruct Q4_K_M](https://huggingface.co/Qwen/Qwen2.5-0.5B-Instruct-GGUF/tree/9217f5db79a29953eb74d5343926648285ec7e67)
with GGUF SHA-256 `74a4da8c9fdbcd15bd1f6d01d621410d31c6fc00986f5eb687824e7b93d7a9db`.
Use the following commands from the checkout with the downloaded model available locally.

```bash
llama-server --host 127.0.0.1 --port 18082 -a qwen-local -c 4096 -t 4 -np 1 \
  -m qwen2.5-0.5b-instruct-q4_k_m.gguf
```

In a second terminal, run two requests and inspect the pending step before continuing.

```bash
cargo build --locked -p forma-service
target/debug/forma-service guided start-v1 plate.json \
  'Mechanical design of a single passive steel mounting plate. Dimensions (width x height x thickness): 60 mm x 40 mm x 3 mm. Loads: unknown. Manufacturing constraints: unknown.' 6
target/debug/forma-service guided run plate.json 18082 qwen-local 60 2
target/debug/forma-service guided show plate.json
target/debug/forma-service guided run plate.json 18082 qwen-local 60
```

- `start FILE BRIEF [ATTEMPTS]` creates a new run and refuses to overwrite. The per-action limit includes the initial attempt and defaults to four, with a supported range of 1–12.
- `run FILE PORT MODEL [TIMEOUT_SECONDS [CALLS]]` resumes. The default timeout is 60 seconds. CALLS limits dispatches in this invocation, including failed requests. The adapter sends temperature 0, seed 42 and at most 512 generated tokens. Keep a single model loaded for a repeatable run.
- `show FILE` reconstructs the pending instructions and results from the journal without contacting a provider. The adjacent lock prevents concurrent CLI writers using the same path.
- The journal includes the brief and model replies. Review it before sharing. Its checksum detects corruption. It cannot authenticate an untrusted file.

A reservation is saved by atomic file replacement before dispatch. A failed call consumes one attempt. Connection failures, timeouts, HTTP 408, 429 and 5xx, invalid model JSON and validation errors retry on the same action with feedback. Backoff starts at 250 ms and doubles up to 4 s. Other transport or configuration errors stop the command. After a crash, use the same run command. It charges the unconfirmed attempt once and reuses validated answers. Only pending inference can repeat. No external tool writes or hardware commands are dispatched here. Exhaustion stops with the remaining work inspectable.

### What v1 checks

Use a single part and explicit millimetres. Give either the ordered envelope shown above or separate labels such as `Width: 35 mm. Height: 20 mm. Thickness: 2 mm.` The profile checks quoted context, positive dimensions against their axes, material text in the brief, short identifiers and a matching component reference. Missing envelope information or an unsupported selection yields a partial result. A successful authoring turn also reports **partial engineering status** because strength, manufacturability and full semantic compliance have no independent evaluator here. Model explanations remain fallible.

The turn uses a Rust-specific v1 profile. It follows the [OpenForma handoff pattern](https://github.com/Mapped-Assembly/OpenForma/blob/dev/docs/external-agent-generation.md). The v1 profile does not support STEP export. Use a registry-driven mechanical job for CAD. The retry boundary is the unanswered action, with no token-level continuation.

### Reproduce the v1 interruption

```bash
cargo test --locked -p forma-core --test guided
python3 tests/test_guided.py
FORMA_TEST_LLAMA_PORT=18082 FORMA_TEST_EVIDENCE=target/live-guided python3 tests/test_guided.py
```

Python only injects faults and checks the CLI. The first Python command uses scripted answers. The second requires the running model and has no fixture fallback. See the [interrupted turn](../evidence/guided/before.json), [request trace](../evidence/guided/requests.json) and [restored result](../evidence/guided/after.json).

| Action | Dispatches | Observed result |
| --- | ---: | --- |
| Domain selection | 1 | Accepted |
| Context | 1 | Accepted |
| Artifact | 4 | Killed runner before delivering reply, injected HTTP 503, injected invalid reference, accepted correction |

Five of the six dispatches reached the model. The injected 503 happened before inference. Each artifact attempt had the same action ID and a distinct submission ID. Reopening the finished job issued zero further requests. The exact call count is a regression check for the pinned case. Other models or builds may need additional corrections.

A second run went directly to llama-server. After two accepted steps, the test paused the server for 10.1 seconds and ran the CLI with a 10-second timeout. The [transport log](../evidence/guided/timeout.log) and [journal](../evidence/guided/timeout.json) show one timed-out request and one successful retry of the same action. The first version passed the timeout text to the model, which then generated invalid identifiers until its four attempts ran out. Transport findings now stay in the journal and only validation feedback changes the model prompt.

To repeat on Linux, use the PID of a dedicated local test server in LLAMA_PID and a fresh plate.json paused after two calls. Run the following from Bash.

```bash
(
  : "${LLAMA_PID:?Set LLAMA_PID to the test llama-server process}"
  trap 'kill -CONT "$LLAMA_PID"' EXIT
  kill -STOP "$LLAMA_PID"
  (sleep 10.1 && kill -CONT "$LLAMA_PID") &
  target/debug/forma-service guided run plate.json 18082 qwen-local 10
)
```

## Open the interrupted turn offline

Build with wasm-bindgen CLI 0.2.108, the wasm32-unknown-unknown target and Node. The generated HTML contains the journal and Rust/WASM runtime. It makes no network requests. Click **Recover interrupted step** for the saved in-flight request and enter a JSON answer matching the displayed schema. **Save checkpoint** downloads JSON for the native runner.

```bash
cargo build --locked --release -p forma-wasm --target wasm32-unknown-unknown
wasm-bindgen target/wasm32-unknown-unknown/release/forma_wasm.wasm --target no-modules --out-dir target/guided
node scripts/html/guided.mjs evidence/guided/before.json target/guided/plate.html
python3 scripts/html/verify_guided.py target/guided/plate.html
```

The last command uses Python Playwright with installed Chromium, or pass `--chromium PATH`. It disables networking, checks the pending action, submits a mismatched component, checks retained progress and supplies the recorded valid answer manually. It compares the computed result with native Rust. This exercises offline validation without fresh browser inference. One Linux Chromium 131.0.6778.204 run opened the 3,881,181-byte file in 0.361 seconds, measured from navigation to the recovery control becoming visible.

To check a fresh local model interruption, point both commands at the
same trace directory. Each run has its own job and action identities.

```sh
FORMA_TEST_LLAMA_PORT=18082 FORMA_TEST_EVIDENCE=target/live-guided python3 tests/test_guided.py
node scripts/html/guided.mjs target/live-guided/before.json target/guided/live.html
python3 scripts/html/verify_guided.py target/guided/live.html --trace target/live-guided
```

For the separate [native simulation handoff](../scripts/html/README.md#resume-a-native-dwell-offline-166),
the exporter saves the controller and MuJoCo state during an action.
