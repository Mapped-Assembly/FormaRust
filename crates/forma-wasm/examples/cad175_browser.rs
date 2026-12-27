//! Offline benchmark adapter, excluded from production browser builds.
#[path = "../../../scripts/cad175/geometry.rs"]
mod geometry;

#[wasm_bindgen::prelude::wasm_bindgen]
pub fn measure(input: &str) -> String {
    geometry::evaluate(input)
        .unwrap_or_else(|error| serde_json::json!({"error":error}))
        .to_string()
}
fn main() {}
