//! Stateless WASM entry point. Keep the execution host and its adapters out of this artifact.
use forma_core::{eco, production::Order, Error};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::json;
use wasm_bindgen::prelude::*;

/// Discover the local operations in this artifact without opening a scene or a service.
#[wasm_bindgen]
pub fn capabilities() -> String {
    json!({
        "schema_id": "forma.advisory-capabilities/1",
        "protocol_version": "1",
        "local": ["planProduction", "evaluateEco"],
        "virtual_execution": false,
        "connected": false,
        "measured_physics": false,
        "eco": {
            "schema_id": eco::VERSION,
            "models": ["water_budget", "conservative_tracer"],
            "max_cells": eco::MAX_CELLS,
            "persistent_environment_state": false
        }
    })
    .to_string()
}

// Pass the source JSON straight to serde. A JS Number round trip can alias distinct u64 revisions.
fn advise<T: DeserializeOwned, R: Serialize>(
    input: &str,
    evaluate: impl FnOnce(T) -> Result<R, Error>,
) -> String {
    #[derive(Serialize)]
    #[serde(rename_all = "lowercase")]
    enum Reply<R> {
        Result(R),
        Error(Error),
    }
    let reply = match serde_json::from_str(input)
        .map_err(|e| Error::new("DECODE", "$", &e.to_string()))
        .and_then(evaluate)
    {
        Ok(result) => Reply::Result(result),
        Err(error) => Reply::Error(error),
    };
    serde_json::to_string(&reply).expect("decisions, EcoIR results and core errors are JSON")
}

/// Accept plan-production JSON and return a JSON result or structured error. No stock is committed.
#[wasm_bindgen(js_name = planProduction)]
pub fn plan_production(input: &str) -> String {
    advise(input, |order: Order| order.plan())
}

/// Accept eco-evaluate JSON and return a JSON result or structured error for the supplied snapshot.
#[wasm_bindgen(js_name = evaluateEco)]
pub fn evaluate_eco(input: &str) -> String {
    advise(input, |request: eco::EvaluationRequest| {
        request.document.evaluate(request.scene.as_ref())
    })
}

/// Read the compiled host profile without initializing an external adapter.
#[wasm_bindgen(js_name = hostCapabilities)]
pub fn host_capabilities() -> String {
    forma_core::capabilities::Host::Advisory
        .report(None)
        .to_string()
}

/// Read-only preflight with structured diagnostics.
#[wasm_bindgen]
pub fn negotiate(input: &str) -> String {
    forma_core::capabilities::Host::Advisory
        .negotiate(input, None)
        .to_string()
}
