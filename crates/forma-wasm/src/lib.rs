//! Thin browser exports of the same Rust execution authority used by native hosts.
use forma_core::{
    execution::{Execution, Feedback, Physics},
    Error,
};
use std::collections::BTreeMap;
use wasm_bindgen::prelude::*;

struct Engine(js_sys::Function);
impl Physics for Engine {
    fn step(&mut self, controls: &BTreeMap<String, f64>) -> Result<Feedback, Error> {
        let result = self
            .0
            .call1(
                &JsValue::NULL,
                &JsValue::from_str(&serde_json::to_string(controls).unwrap()),
            )
            .map_err(|e| Error::new("PHYSICS", "step", &format!("{e:?}")))?;
        serde_json::from_str(
            &result
                .as_string()
                .ok_or_else(|| Error::new("PHYSICS", "step", "Expected feedback JSON"))?,
        )
        .map_err(|e| Error::new("PHYSICS", "step", &e.to_string()))
    }
}
fn js_error(e: impl std::fmt::Display) -> JsValue {
    js_sys::Error::new(&e.to_string()).into()
}
/// Owns task state and physics stepping; JavaScript receives only commands and snapshots.
#[wasm_bindgen]
pub struct Runtime {
    execution: Execution,
    engine: Engine,
    config: serde_json::Value,
}
#[wasm_bindgen]
impl Runtime {
    /// Construct a validated paused runtime around a low-level MuJoCo stepping binding.
    #[wasm_bindgen(constructor)]
    pub fn new(
        package: &str,
        task: &str,
        config: &str,
        timestep: f64,
        initial: &str,
        step: js_sys::Function,
    ) -> Result<Runtime, JsValue> {
        let package = serde_json::from_str(package).map_err(js_error)?;
        let task = serde_json::from_str(task).map_err(js_error)?;
        let config = serde_json::from_str(config).map_err(js_error)?;
        let initial = serde_json::from_str(initial).map_err(js_error)?;
        Ok(Self {
            execution: Execution::new(&package, &task, &config, timestep, initial)
                .map_err(js_error)?,
            engine: Engine(step),
            config,
        })
    }
    /// Resume the Rust-owned simulation clock.
    pub fn start(&mut self) -> Result<(), JsValue> {
        self.execution.start().map_err(js_error)
    }
    /// Pause simulation and task dwell together.
    pub fn pause(&mut self) {
        self.execution.pause();
    }
    /// Stop permanently.
    pub fn cancel(&mut self) {
        self.execution.cancel();
    }
    /// Advance local physics, bounded by the Rust scheduler.
    pub fn advance(&mut self, seconds: f64) -> Result<(), JsValue> {
        self.execution
            .advance(seconds, &mut self.engine)
            .map_err(js_error)
    }
    /// Project current physics feedback using a trusted host observation request.
    pub fn observe(&self, request: &str) -> Result<String, JsValue> {
        let request: forma_core::observation::ObservationRequest =
            serde_json::from_str(request).map_err(js_error)?;
        let feedback = self.execution.observation_feedback().map_err(js_error)?;
        let observation = request.project(&self.config, feedback).map_err(js_error)?;
        serde_json::to_string(&observation).map_err(js_error)
    }
    /// Read authoritative state, including completion receipts.
    pub fn snapshot(&self) -> String {
        self.execution.snapshot().to_string()
    }
}

/// Browser binding of the existing authoritative scene editor, not a second editor.
#[wasm_bindgen]
pub struct Scene {
    editor: forma_core::edit::Editor,
}
#[wasm_bindgen]
impl Scene {
    /// Import an OI document using the same importer as the native service.
    #[wasm_bindgen(constructor)]
    pub fn new(document: &str, id: &str) -> Result<Scene, JsValue> {
        let value: serde_json::Value = serde_json::from_str(document).map_err(js_error)?;
        let scene = if value["format"] == "astra.scene" {
            forma_core::oi::import(document, id)
        } else {
            forma_core::Scene::from_json(document)
        }
        .map_err(js_error)?;
        Ok(Self {
            editor: forma_core::edit::Editor::new(scene).map_err(js_error)?,
        })
    }
    /// Read a serialized immutable snapshot.
    pub fn snapshot(&self) -> String {
        serde_json::to_string(self.editor.scene()).unwrap()
    }
    /// Read available commands from the Rust core.
    pub fn capabilities(&self) -> String {
        serde_json::to_string(&self.editor.capabilities()).unwrap()
    }
    /// Commit a revision-checked edit, retaining Rust undo/redo and retry semantics.
    pub fn apply(&mut self, command: &str) -> Result<String, JsValue> {
        let command = forma_core::edit::Command::from_json(command).map_err(js_error)?;
        serde_json::to_string(&self.editor.apply(command).map_err(js_error)?).map_err(js_error)
    }
}

/// Validate a compiled MuJoCo model through the shared native/WASM contract.
#[wasm_bindgen]
pub fn bind_model(config: &str, model: &str) -> Result<String, JsValue> {
    let c = serde_json::from_str(config).map_err(js_error)?;
    let m = serde_json::from_str(model).map_err(js_error)?;
    serde_json::to_string(&forma_core::physics::bind(&c, &m).map_err(js_error)?).map_err(js_error)
}
/// Validate initial gravity load through the same core used by native execution.
#[wasm_bindgen]
pub fn check_neutral(
    config: &str,
    model: &str,
    bindings: &str,
    bias: Vec<f64>,
) -> Result<(), JsValue> {
    forma_core::physics::neutral(
        &serde_json::from_str(config).map_err(js_error)?,
        &serde_json::from_str(model).map_err(js_error)?,
        &serde_json::from_str::<Vec<forma_core::physics::Binding>>(bindings).map_err(js_error)?,
        &bias,
    )
    .map_err(js_error)
}
/// Validate artifact bytes in Rust before the engine can consume them.
#[wasm_bindgen]
pub fn verify_asset(path: &str, bytes: &[u8], sha256: &str) -> Result<(), JsValue> {
    forma_core::physics::verify_asset(path, bytes, sha256).map_err(js_error)
}

/// Resolve only verified MJCF dependencies using the shared native input contract.
#[wasm_bindgen]
pub fn prepare_model(config: &str, xml: &str) -> Result<String, JsValue> {
    let c = serde_json::from_str(config).map_err(js_error)?;
    serde_json::to_string(&forma_core::physics::prepare(&c, xml).map_err(js_error)?)
        .map_err(js_error)
}
