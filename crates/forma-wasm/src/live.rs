//! Browser storage boundary for the shared workcell archive.
use super::*;
use forma_core::execution::live::{Cursor, Files};

/// Validated immutable checkpoint, retained only during staging.
#[wasm_bindgen]
pub struct LivePackage(Files, Cursor);

#[wasm_bindgen]
impl LivePackage {
    /// Read archive bytes without creating an engine.
    #[wasm_bindgen(constructor)]
    pub fn new(bytes: &[u8]) -> Result<LivePackage, JsValue> {
        let (files, cursor) = Cursor::read(bytes).map_err(js_error)?;
        Ok(Self(files, cursor))
    }
    /// Complete inventory, including nested binary assets.
    pub fn names(&self) -> String {
        serde_json::json!(self.0.keys().collect::<Vec<_>>()).to_string()
    }
    /// Copy a named input from the closed inventory.
    pub fn file(&self, name: &str) -> Result<Vec<u8>, JsValue> {
        self.0
            .get(name)
            .cloned()
            .ok_or_else(|| js_error("Missing live file"))
    }
    /// Outstanding work for explicit review with a new session.
    pub fn pending(&self) -> String {
        serde_json::json!({"instance":self.1.last_instance(),"steps":self.1.remaining()})
            .to_string()
    }
    /// Integer simulation tick.
    pub fn tick(&self) -> u32 {
        self.1.tick() as u32
    }

    /// Rebuild on a private workcell, without importing a session.
    pub fn reconstruct(&self, runtime: &mut Runtime) -> Result<(), JsValue> {
        runtime
            .execution
            .reconstruct_live(&self.1, &mut runtime.engine)
            .map_err(js_error)
    }
    /// Compare the private replay using joint addresses from the compiled model.
    pub fn verify_replay(
        &self,
        values: &[f64],
        metadata: &str,
        velocity: usize,
        warmstart: usize,
    ) -> Result<Vec<f64>, JsValue> {
        let model = serde_json::from_str(metadata).map_err(js_error)?;
        self.1
            .verified_replay(values, &model, velocity, warmstart)
            .map(|s| s.to_vec())
            .map_err(js_error)
    }

    /// Check exact readback after installation.
    pub fn verify(&self, values: &[f64]) -> Result<Vec<f64>, JsValue> {
        self.1
            .verified_state(values)
            .map(|s| s.to_vec())
            .map_err(js_error)
    }
}

#[wasm_bindgen]
impl Runtime {
    /// Execute against the worker-owned inventory without stepping the engine.
    pub fn live_inventory(&mut self, input: &str) -> Result<String, JsValue> {
        self.execution
            .live_inventory(input)
            .map(|r| r.to_string())
            .map_err(super::core_error)
    }
    /// Save the frozen interactive cursor and its immutable source files.
    pub fn save_live(
        &self,
        package: &[u8],
        config: &[u8],
        observation: &[u8],
        model: &[u8],
        values: &[f64],
        remaining: &str,
    ) -> Result<Vec<u8>, JsValue> {
        let files = forma_core::execution::live::INPUTS
            .into_iter()
            .zip([package, config, observation, model])
            .map(|(name, data)| (name.to_owned(), data.to_vec()))
            .collect();
        self.execution
            .save_live(
                files,
                values.to_vec(),
                serde_json::from_str(remaining).map_err(js_error)?,
            )
            .map_err(js_error)
    }
    /// Explicit deterministic single-step control for a paused interactive worker.
    pub fn live_steps(&mut self, steps: u32) -> Result<(), JsValue> {
        self.execution
            .advance_live(steps.into(), &mut self.engine)
            .map_err(js_error)
    }
}

/// Owned inventory for a single browser capture.
#[wasm_bindgen]
#[derive(Default)]
pub struct LiveFiles(Files);

#[wasm_bindgen]
impl LiveFiles {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    /// Validate an interactive folder before the worker loads its model.
    pub fn validate(self) -> Result<(), JsValue> {
        forma_core::execution::live::check_inputs(&self.0)
            .map(|_| ())
            .map_err(js_error)
    }

    pub fn add(&mut self, name: String, bytes: Vec<u8>) -> Result<(), JsValue> {
        forma_core::archive::add(&mut self.0, name, bytes).map_err(js_error)
    }

    pub fn save(
        self,
        runtime: &Runtime,
        values: &[f64],
        remaining: &str,
    ) -> Result<Vec<u8>, JsValue> {
        runtime
            .execution
            .save_live(
                self.0,
                values.to_vec(),
                serde_json::from_str(remaining).map_err(js_error)?,
            )
            .map_err(js_error)
    }
}

/// Branch a frozen capture. The host restores the returned archive in a new worker.
#[wasm_bindgen]
pub fn fork_live(bytes: &[u8], nonce: &str) -> Result<Vec<u8>, JsValue> {
    forma_core::execution::live::fork_checkpoint(bytes, nonce).map_err(js_error)
}

/// Package the frozen worker's capture without transporting any host credentials.
#[wasm_bindgen]
pub fn export_live_html(
    bytes: Vec<u8>,
    runtime: &str,
    viewer: Vec<u8>,
    worker: Vec<u8>,
    forma: Vec<u8>,
    mujoco: Vec<u8>,
    notices: Vec<u8>,
) -> Result<String, JsValue> {
    let kit = [
        ("viewer", viewer),
        ("worker", worker),
        ("forma", forma),
        ("mujoco", mujoco),
        ("notices", notices),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect();
    let runtime = serde_json::from_str(runtime).map_err(js_error)?;
    forma_core::html::export_live_html(&runtime, &kit, &[bytes], false)
        .map(|(html, _)| html)
        .map_err(js_error)
}

/// Bounded, run-specific physical transfer trial. All requests go through the
/// same shared execution owner that verified the incoming fork.
#[wasm_bindgen]
pub struct DeliveryTrial(forma_core::execution::DeliveryTrial);

#[wasm_bindgen]
impl DeliveryTrial {
    /// Bind a new local session. A recording cannot be used as a runtime.
    #[wasm_bindgen(constructor)]
    pub fn new(
        runtime: &mut Runtime,
        gate: &str,
        goals: &str,
        nonce: String,
    ) -> Result<DeliveryTrial, JsValue> {
        let goals = serde_json::from_str(goals).map_err(js_error)?;
        forma_core::execution::DeliveryTrial::new(&mut runtime.execution, gate, goals, nonce)
            .map(Self)
            .map_err(js_error)
    }

    /// Read the initial frame with zero steps or request a bounded batch.
    pub fn advance(&mut self, runtime: &mut Runtime, count: u32) -> Result<String, JsValue> {
        self.0
            .advance(&mut runtime.execution, &mut runtime.engine, count as usize)
            .map(|v| v.to_string())
            .map_err(js_error)
    }
}
