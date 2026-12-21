# Guided mechanical projects with a local model

First guided slice of [#166](https://github.com/Mapped-Assembly/FormaRust/issues/166).
The Rust core requests domain selection, context, then one passive mechanical part and its component.
A local model answers one JSON schema at a time. Rust owns validation, retry decisions and the journal.
The service CLI uses curl for loopback HTTP. It runs without the Python service, a hosted provider or a token.

## Run locally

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
target/debug/forma-service guided start plate.json \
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

## What is checked

Use a single part and explicit millimetres. Give either the ordered envelope shown above or separate labels such as `Width: 35 mm. Height: 20 mm. Thickness: 2 mm.` The profile checks quoted context, positive dimensions against their axes, material text in the brief, short identifiers and a matching component reference. Missing envelope information or an unsupported selection yields a partial result. A successful authoring turn also reports **partial engineering status** because strength, manufacturability and full semantic compliance have no independent evaluator here. Model explanations remain fallible.

The turn uses a Rust-specific v1 profile. It follows the [OpenForma handoff pattern](https://github.com/Mapped-Assembly/OpenForma/blob/dev/docs/external-agent-generation.md). Python checkpoint interchange, multi-domain composition, CAD construction and simulation checkpoint export remain separate work. The retry boundary is the unanswered action, with no token-level continuation.

## Reproduce the interruption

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
