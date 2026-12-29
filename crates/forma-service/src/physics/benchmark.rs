//! Optional diagnostics for a single headless execution. Neither the controller
//! nor the portable execution report consumes host timings.
use super::{engine_version, mjData, Engine, Error, Feedback, Physics};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

#[derive(Default)]
struct Calls {
    elapsed: Duration,
    iterations: u64,
    truncated: bool,
}

impl Calls {
    fn observe(&mut self, elapsed: Duration, data: &mjData) {
        self.elapsed += elapsed;
        // MuJoCo exports fixed-size per-island stats for the most recent
        // solve. Capture them before the feedback refresh overwrites them.
        // An unpartitioned solve uses slot 0 even without island detection.
        let islands = data.nisland.max(1) as usize;
        self.truncated |= islands > data.solver_niter.len();
        self.iterations += data
            .solver_niter
            .iter()
            .take(islands)
            .map(|&n| n as u64)
            .sum::<u64>();
    }
}

#[derive(Default)]
pub(super) struct Cost {
    steps: u64,
    step: Calls,
    forward: Calls,
}

impl Cost {
    /// # Safety
    /// Both calls must operate on the supplied live data and keep it valid.
    pub(super) unsafe fn measure(
        &mut self,
        data: *mut mjData,
        step: impl FnOnce(),
        forward: impl FnOnce(),
    ) {
        let start = Instant::now();
        step();
        self.step.observe(start.elapsed(), unsafe { &*data });
        let start = Instant::now();
        forward();
        self.forward.observe(start.elapsed(), unsafe { &*data });
        self.steps += 1;
    }

    pub(super) fn report(
        &self,
        status: &Value,
        timestep_s: f64,
        simulated_s: f64,
        wall: Duration,
        output: &[u8],
    ) -> Value {
        json!({
            "schema": "forma.execution-benchmark.v1",
            "report_sha256": format!("{:x}", Sha256::digest(output)),
            "host": "native-rust", "engine_version": engine_version(), "status": status,
            "steps": self.steps, "timestep_s": timestep_s, "simulated_s": simulated_s,
            "wall_s": wall.as_secs_f64(), "render_s": 0.0,
            "mj_step_s": self.step.elapsed.as_secs_f64(),
            "mj_forward_s": self.forward.elapsed.as_secs_f64(),
            "solver_s": (self.step.elapsed + self.forward.elapsed).as_secs_f64(),
            "mj_step_iterations": self.step.iterations,
            "mj_forward_iterations": self.forward.iterations,
            "iterations_truncated": self.step.truncated || self.forward.truncated,
        })
    }
}

/// Ordinary executions and preview forks never read per-step clocks.
pub(super) struct Measured<'a> {
    pub engine: &'a mut Engine,
    pub cost: &'a mut Cost,
}

impl Physics for Measured<'_> {
    fn step(&mut self, controls: &BTreeMap<String, f64>) -> Result<Feedback, Error> {
        Ok(self
            .engine
            .step_data(self.engine.data, controls, Some(self.cost)))
    }
}
