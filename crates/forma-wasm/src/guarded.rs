//! Transactional fixed-tick execution for a host with disposable MuJoCo state.

use super::{core_error, js_error, Engine, Execution};
use forma_core::execution::guarded::{GuardedExecution, MotionGuard};
use wasm_bindgen::prelude::*;

/// The guarded host cannot call the ordinary Runtime's unchecked stepping methods.
#[wasm_bindgen]
pub struct GuardedRuntime(GuardedExecution);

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
        let initial = serde_json::from_str(initial).map_err(js_error)?;
        let guard: MotionGuard = serde_json::from_str(guard).map_err(js_error)?;
        let mut execution =
            Execution::new(&package, &task, &config, timestep, initial).map_err(core_error)?;
        execution.start().map_err(core_error)?;
        GuardedExecution::new(execution, &config, guard)
            .map(Self)
            .map_err(core_error)
    }

    /// The callback steps an isolated copy. Preview discards both candidates.
    pub fn trial_tick(&mut self, step: js_sys::Function, commit: bool) -> Result<JsValue, JsValue> {
        let mut scratch = Engine::new(step).map_err(core_error)?;
        let (report, candidate) = self.0.trial_tick(&mut scratch).map_err(core_error)?;
        // Finish all fallible conversion before publishing either half of a tick.
        let candidate = candidate.filter(|_| commit);
        let mut response = serde_json::to_value(report).map_err(js_error)?;
        response["committed"] = candidate.is_some().into();
        let result = js_sys::JSON::parse(&response.to_string())?;
        if let Some(next) = candidate {
            self.0 = next;
        }
        Ok(result)
    }

    /// Verify an independently moving obstacle without advancing the task clock.
    pub fn move_obstacle(&mut self, request: &str) -> Result<String, JsValue> {
        let request = serde_json::from_str(request).map_err(js_error)?;
        let report = self.0.move_obstacle(&request).map_err(core_error)?;
        serde_json::to_string(&report).map_err(js_error)
    }

    /// Return only the last committed task and scene.
    pub fn snapshot(&self) -> String {
        self.0.snapshot().to_string()
    }
}
