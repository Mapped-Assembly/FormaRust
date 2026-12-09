# Goose P0 compatibility spike

Tracks #52. This isolated Cargo workspace tests exact oi-kit alpha.15 pins alongside forma-core without changing the production workspace, service or WASM dependency graph. It is a dependency/API compile probe, not a functioning agent or physics benchmark.

## Run
Rust 1.95.0 or later:
```sh
cargo test --manifest-path spikes/goose/Cargo.toml
```

CI covers Windows and Linux without credentials. Direct pins match the documented example; transitive dependencies are not yet lockfile-pinned. Generate and review a lockfile after successful resolution.

## Verified by upstream documentation, not execution
- Native StateMachine, ToolOperation, InferenceRunner, SessionLoader and EffectHandler.
- Typed tools, cancellation, session effects, max-turn operation, provider choice, usage events.
- Apache-2.0 upstream project license; transitive licensing still needs review.
- Official example uses a tool-capable OpenAI model configured by environment; no credentials in source.

## Next validation gate
Implement a minimal restricted typed observation tool and a deterministic mock-provider session with a tool result followed by another inference step. Verify cancellation, bounded turns, persisted conversation and usage. Run an explicit opt-in live provider trial with a time/token budget. No shell/filesystem/network tools exposed to the model beyond the selected provider transport. Do not treat this compile probe as proof of successful tool execution.

If native integration is blocked, evaluate Goose as a subprocess via ACP with scoped MCP tools. Keep world authority in FormaRust either way.

References:
- https://goose-docs.ai/docs/oi-kit/hello-world/
- https://docs.rs/crate/oi-kit-agent/0.1.0-alpha.15
- https://github.com/aaif-goose/goose
