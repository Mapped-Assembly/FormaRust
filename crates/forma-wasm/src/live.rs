//! Browser storage boundary for the shared workcell archive.
use super::*;
use forma_core::{
    execution::live::{Cursor, Files},
    live_checkpoint::LiveCheckpoint,
};

/// Validated checkpoint. A study retains its core state for continued stepping.
#[wasm_bindgen]
pub struct LivePackage(Files, LiveCheckpoint);

impl LivePackage {
    fn cursor(&self) -> Result<&Cursor, JsValue> {
        match &self.1 {
            LiveCheckpoint::Machine(cursor) => Ok(cursor),
            _ => Err(js_error("Expected machine checkpoint")),
        }
    }
}

#[wasm_bindgen]
impl LivePackage {
    /// Read archive bytes without creating an engine.
    #[wasm_bindgen(constructor)]
    pub fn new(bytes: &[u8]) -> Result<LivePackage, JsValue> {
        let (files, cursor) = LiveCheckpoint::read(bytes, false).map_err(js_error)?;
        Ok(Self(files, cursor))
    }
    /// Return the verified measurement snapshot, or none for a physical machine.
    pub fn study_snapshot(&self) -> Option<String> {
        match &self.1 {
            LiveCheckpoint::Study(study) => Some(study.snapshot().to_string()),
            _ => None,
        }
    }
    /// Request complete model steps. The core owns all balances and verdicts.
    pub fn study_steps(&mut self, steps: u32) -> Result<(), JsValue> {
        match &mut self.1 {
            LiveCheckpoint::Study(study) => study.advance(steps.into()).map_err(js_error),
            _ => Err(js_error("Expected study checkpoint")),
        }
    }
    /// Capture a portable study without exporting a browser clock.
    pub fn save_study(&self) -> Result<Vec<u8>, JsValue> {
        match &self.1 {
            LiveCheckpoint::Study(study) => study.save().map_err(js_error),
            _ => Err(js_error("Expected study checkpoint")),
        }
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
    /// Original scene and input pins for verifying a Cartesian reopen.
    pub fn world_sha256(&self) -> Result<Option<String>, JsValue> {
        Ok(self.cursor()?.world_sha256().map(str::to_owned))
    }
    /// Outstanding work for explicit review with a new session.
    pub fn pending(&self) -> Result<String, JsValue> {
        let cursor = self.cursor()?;
        Ok(
            serde_json::json!({"instance":cursor.last_instance(),"steps":cursor.remaining()})
                .to_string(),
        )
    }
    /// Integer simulation tick.
    pub fn tick(&self) -> Result<u32, JsValue> {
        Ok(self.cursor()?.tick() as u32)
    }

    /// Rebuild on a private workcell, without importing a session.
    pub fn reconstruct(&self, runtime: &mut Runtime) -> Result<(), JsValue> {
        runtime
            .execution
            .reconstruct_live(self.cursor()?, &mut runtime.engine)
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
        self.cursor()?
            .verified_replay(values, &model, velocity, warmstart)
            .map(|s| s.to_vec())
            .map_err(js_error)
    }

    /// Check exact readback after installation.
    pub fn verify(&self, values: &[f64]) -> Result<Vec<f64>, JsValue> {
        self.cursor()?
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
