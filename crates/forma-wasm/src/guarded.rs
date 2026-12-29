//! Transactional fixed-tick execution for a host with disposable MuJoCo state.

use super::{core_error, js_error, Engine, Feedback};
use forma_core::execution::guarded::{GuardedExecution, MotionGuard};
use wasm_bindgen::prelude::*;

/// The guarded host cannot call the ordinary Runtime's unchecked stepping methods.
#[wasm_bindgen]
pub struct GuardedRuntime {
    run: GuardedExecution,
    axes: Vec<String>,
}

#[wasm_bindgen]
impl GuardedRuntime {
    /// Bind the task and its scene before exposing any way to step the engine.
    #[wasm_bindgen(constructor)]
    pub fn new(
        package: &str,
        task: &str,
        config: &str,
        timestep: f64,
        initial: &str,
        guard: &str,
    ) -> Result<GuardedRuntime, JsValue> {
        let package = serde_json::from_str(package).map_err(js_error)?;
        let task = serde_json::from_str(task).map_err(js_error)?;
        let config = serde_json::from_str(config).map_err(js_error)?;
        let initial: Feedback = serde_json::from_str(initial).map_err(js_error)?;
        let guard: MotionGuard = serde_json::from_str(guard).map_err(js_error)?;
        let axes = initial.positions.keys().cloned().collect();
        let run = GuardedExecution::start(&package, &task, &config, timestep, initial, guard)
            .map_err(core_error)?;
        Ok(Self { run, axes })
    }

    /// Keep the versioned checkpoint opaque to the host. Numeric engine state
    /// crosses the ABI in binary to preserve every integration word.
    pub fn checkpoint(&self, integration: Vec<f64>) -> Result<String, JsValue> {
        self.run.checkpoint(integration).map_err(core_error)
    }

    /// Ask the host to stage the verified integration vector on disposable
    /// data. The callback returns measured feedback without stepping the model.
    pub fn restore(&mut self, checkpoint: &str, stage: js_sys::Function) -> Result<(), JsValue> {
        let saved = self.run.read_checkpoint(checkpoint).map_err(core_error)?;
        let controls = js_sys::Map::new();
        for axis in &self.axes {
            let value = saved
                .control(axis)
                .ok_or_else(|| js_error("Missing checkpoint control"))?;
            controls.set(&JsValue::from_str(axis), &JsValue::from_f64(value));
        }
        let integration = js_sys::Float64Array::from(saved.integration());
        let feedback = stage
            .call2(&JsValue::NULL, &integration, &controls)?
            .as_string()
            .ok_or_else(|| js_error("Expected staged feedback JSON"))?;
        let actual = serde_json::from_str(&feedback).map_err(js_error)?;
        self.run = self.run.restore(saved, actual).map_err(core_error)?;
        Ok(())
    }

    /// The callback steps an isolated copy. Preview discards both candidates.
    pub fn trial_tick(&mut self, step: js_sys::Function, commit: bool) -> Result<JsValue, JsValue> {
        let mut scratch = Engine::new(step).map_err(core_error)?;
        let (report, candidate) = self.run.trial_tick(&mut scratch).map_err(core_error)?;
        // Finish all fallible conversion before publishing either half of a tick.
        let candidate = candidate.filter(|_| commit);
        let mut response = serde_json::to_value(report).map_err(js_error)?;
        response["committed"] = candidate.is_some().into();
        let result = js_sys::JSON::parse(&response.to_string())?;
        if let Some(next) = candidate {
            self.run = next;
        }
        Ok(result)
    }

    /// Verify an independently moving obstacle without advancing the task clock.
    pub fn move_obstacle(&mut self, request: &str) -> Result<String, JsValue> {
        let request = serde_json::from_str(request).map_err(js_error)?;
        let report = self.run.move_obstacle(&request).map_err(core_error)?;
        serde_json::to_string(&report).map_err(js_error)
    }

    /// Return only the last committed task and scene.
    pub fn snapshot(&self) -> String {
        self.run.snapshot().to_string()
    }
}
