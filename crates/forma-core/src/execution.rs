//! Single-owner machine execution. Physics bindings only exchange controls and observations.
use crate::Error;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

type Map = BTreeMap<String, f64>;
/// Physics boundary; no task progression or scheduling belongs in an implementation.
pub trait Physics {
    /// Advance exactly one model timestep using complete axis controls.
    fn step(&mut self, controls: &Map) -> Result<Feedback, Error>;
}
/// Observed state from the physics engine; never commanded positions.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Feedback {
    /// Engine simulation time.
    pub time_s: f64,
    /// Actual scalar joint values in declared units.
    pub positions: Map,
    /// Physical observations addressed by the package's condition names.
    pub observations: Map,
    /// Engine or physical-limit error, if any.
    pub fault: Option<String>,
    /// Native limited scalar joints: position, lower, upper, unit factor.
    pub joints: Vec<[f64; 4]>,
}
#[derive(Clone, Deserialize)]
struct Axis {
    axis_id: String,
    minimum: f64,
    maximum: f64,
    neutral: f64,
    max_rate: f64,
}
#[derive(Clone, Deserialize)]
struct Parameter {
    minimum: f64,
    maximum: f64,
}
#[derive(Clone, Deserialize)]
struct Condition {
    observation: String,
    operator: String,
    value: f64,
}
#[derive(Clone, Deserialize)]
struct Completion {
    source: String,
    positions: bool,
    tolerance: f64,
    conditions: Vec<Condition>,
    dwell_s: f64,
    timeout_s: f64,
}
#[derive(Clone, Deserialize)]
struct Action {
    action_id: String,
    handler: String,
    parameters: BTreeMap<String, Parameter>,
    parameter_axes: BTreeMap<String, String>,
    targets: Map,
    rates: Map,
    completion: Completion,
    tool_parameters: Vec<String>,
}
#[derive(Clone, Deserialize)]
struct Invocation {
    action_id: String,
    parameters: Map,
}
/// Rust-owned execution state, shared by native and WASM hosts.
pub struct Execution {
    limits: Value,
    actions: Vec<(Action, Map)>,
    axes: Vec<Axis>,
    controls: Map,
    starts: Map,
    current: usize,
    elapsed: f64,
    duration: f64,
    satisfied: Option<f64>,
    timestep: f64,
    remainder: f64,
    status: String,
    feedback: Feedback,
    receipts: Vec<Value>,
    error: Option<String>,
}
fn fail(message: &str) -> Error {
    Error::new("EXECUTION", "runtime", message)
}
impl Execution {
    /// Validate the complete task before allowing any actuator change.
    pub fn new(
        package: &Value,
        task: &Value,
        config: &Value,
        timestep: f64,
        initial: Feedback,
    ) -> Result<Self, Error> {
        if config["format"] != "forma.mujoco-joints"
            || config["version"] != 1
            || config["definition"] != package["definition"]
            || package["format"] != "forma.machine-package"
            || task["format"] != "forma.native-runtime-task"
            || package["version"] != 1
            || task["version"] != 1
            || package["definition"]["machine_id"] != task["machine_id"]
            || !task["configuration_sha256"]
                .as_str()
                .is_some_and(|s| s.len() == 64)
            || package["adapter"]["configuration_sha256"] != task["configuration_sha256"]
            || !timestep.is_finite()
            || timestep <= 0.0
            || timestep > 0.1
        {
            return Err(fail("Incompatible package, task pin, or timestep"));
        }
        let actual_pin = format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(config).map_err(|e| fail(&e.to_string()))?)
        );
        if task["configuration_sha256"] != actual_pin {
            return Err(fail("Configuration content does not match its task pin"));
        }
        let decode = |e: serde_json::Error| fail(&e.to_string());
        let axes: Vec<Axis> =
            serde_json::from_value(package["definition"]["axes"].clone()).map_err(decode)?;
        let definitions: Vec<Action> =
            serde_json::from_value(package["actions"].clone()).map_err(decode)?;
        let invocations: Vec<Invocation> =
            serde_json::from_value(task["actions"].clone()).map_err(decode)?;
        let controls: Map = axes
            .iter()
            .map(|a| (a.axis_id.clone(), a.neutral))
            .collect();
        if axes.is_empty()
            || controls.len() != axes.len()
            || invocations.is_empty()
            || initial.fault.is_some()
        {
            return Err(fail("Empty task, duplicate axes, or initial physics fault"));
        }
        for a in &axes {
            if ![a.minimum, a.maximum, a.neutral, a.max_rate]
                .iter()
                .all(|n| n.is_finite())
                || a.minimum > a.neutral
                || a.neutral > a.maximum
                || a.max_rate <= 0.0
            {
                return Err(fail("Invalid axis limits"));
            }
        }
        let mut actions = Vec::new();
        for call in invocations {
            let matches: Vec<_> = definitions
                .iter()
                .filter(|a| a.action_id == call.action_id)
                .collect();
            if matches.len() != 1 {
                return Err(fail("Missing or ambiguous action"));
            }
            let a = matches[0].clone();
            let c = &a.completion;
            if a.handler != "move"
                || !a.tool_parameters.is_empty()
                || c.source != "simulated"
                || ![c.tolerance, c.dwell_s, c.timeout_s]
                    .iter()
                    .all(|v| v.is_finite())
                || c.tolerance < 0.0
                || c.dwell_s < 0.0
                || c.timeout_s <= c.dwell_s
                || call.parameters.len() != a.parameters.len()
            {
                return Err(fail("Unsupported action or invalid completion contract"));
            }
            let mut targets = a.targets.clone();
            for (name, p) in &a.parameters {
                let v = *call
                    .parameters
                    .get(name)
                    .ok_or_else(|| fail("Missing parameter"))?;
                let axis = a
                    .parameter_axes
                    .get(name)
                    .ok_or_else(|| fail("Missing parameter axis"))?;
                if !v.is_finite()
                    || v < p.minimum
                    || v > p.maximum
                    || targets.insert(axis.clone(), v).is_some()
                {
                    return Err(fail("Invalid or duplicate target"));
                }
            }
            if targets.is_empty() {
                return Err(fail("Empty action targets"));
            }
            for (id, v) in &targets {
                let axis = axes
                    .iter()
                    .find(|x| x.axis_id == *id)
                    .ok_or_else(|| fail("Unknown target axis"))?;
                let rate = *a.rates.get(id).unwrap_or(&axis.max_rate);
                if !v.is_finite()
                    || *v < axis.minimum
                    || *v > axis.maximum
                    || !rate.is_finite()
                    || rate <= 0.0
                    || rate > axis.max_rate
                {
                    return Err(fail("Target or rate exceeds axis limits"));
                }
            }
            for condition in &c.conditions {
                if !["gte", "lte", "gt", "lt", "eq"].contains(&condition.operator.as_str())
                    || !condition.value.is_finite()
                    || !initial.observations.contains_key(&condition.observation)
                {
                    return Err(fail("Unsupported or absent physical observation"));
                }
            }
            actions.push((a, targets));
        }
        let mut result = Self {
            limits: config["physical_limits"].clone(),
            axes,
            actions,
            starts: controls.clone(),
            controls,
            current: 0,
            elapsed: 0.0,
            duration: 0.0,
            satisfied: None,
            timestep,
            remainder: 0.0,
            status: "ready".into(),
            feedback: initial,
            receipts: vec![],
            error: None,
        };
        result.validate_feedback(&result.feedback)?;
        result.begin();
        Ok(result)
    }
    fn begin(&mut self) {
        self.starts = self.controls.clone();
        self.elapsed = 0.0;
        self.satisfied = None;
        let (action, targets) = &self.actions[self.current];
        self.duration = targets
            .iter()
            .map(|(id, v)| {
                let axis = self.axes.iter().find(|a| a.axis_id == *id).unwrap();
                (v - self.controls[id]).abs() / action.rates.get(id).unwrap_or(&axis.max_rate)
            })
            .fold(0.0, f64::max);
    }
    fn validate_feedback(&self, f: &Feedback) -> Result<(), Error> {
        if let Some(error) = &f.fault {
            return Err(fail(error));
        }
        if !self.limits.is_null() {
            let penetration = self.limits["penetration_mm"]
                .as_f64()
                .ok_or_else(|| fail("Missing penetration limit"))?;
            if f.observations
                .get("max_penetration_mm")
                .is_none_or(|v| *v > penetration)
            {
                return Err(fail("Physical penetration limit exceeded"));
            }
            for [position, lower, upper, factor] in &f.joints {
                let key = if *factor == 0.001 {
                    "joint_linear_mm"
                } else {
                    "joint_angular_degree"
                };
                let tolerance = self.limits[key]
                    .as_f64()
                    .ok_or_else(|| fail("Missing native excursion limit"))?
                    * factor;
                if ![position, lower, upper, factor]
                    .iter()
                    .all(|v| v.is_finite())
                    || *position < lower - tolerance
                    || *position > upper + tolerance
                {
                    return Err(fail("Native joint excursion limit exceeded"));
                }
            }
        }
        if !f.time_s.is_finite()
            || f.positions.len() != self.axes.len()
            || self
                .axes
                .iter()
                .any(|a| !f.positions.get(&a.axis_id).is_some_and(|v| v.is_finite()))
            || f.observations.values().any(|v| !v.is_finite())
        {
            return Err(fail("Incomplete or nonfinite physics feedback"));
        }
        Ok(())
    }
    /// Start or resume. Completed and faulted runs require a new instance.
    pub fn start(&mut self) -> Result<(), Error> {
        if !["ready", "paused"].contains(&self.status.as_str()) {
            return Err(fail("Run cannot start in this state"));
        }
        self.status = "running".into();
        Ok(())
    }
    /// Pause without advancing simulation or dwell clocks.
    pub fn pause(&mut self) {
        if self.status == "running" {
            self.status = "paused".into();
            self.remainder = 0.0;
        }
    }
    /// Cancel irreversibly; no later action can be dispatched.
    pub fn cancel(&mut self) {
        if ["ready", "paused", "running"].contains(&self.status.as_str()) {
            self.status = "cancelled".into();
            self.remainder = 0.0;
        }
    }
    /// Consume a bounded wall interval; no network or UI polling controls physics.
    pub fn advance<P: Physics>(&mut self, seconds: f64, physics: &mut P) -> Result<(), Error> {
        if !seconds.is_finite() || !(0.0..=0.1).contains(&seconds) {
            return Err(fail("Advance must be between zero and 100 ms"));
        }
        if self.status != "running" {
            return Ok(());
        }
        self.remainder += seconds;
        while self.remainder + 1e-12 >= self.timestep && self.status == "running" {
            if let Err(e) = self.tick(physics) {
                self.error = Some(e.to_string());
                self.status = "faulted".into();
                self.remainder = 0.0;
                return Err(e);
            }
            self.remainder = (self.remainder - self.timestep).max(0.0);
        }
        Ok(())
    }
    fn tick<P: Physics>(&mut self, physics: &mut P) -> Result<(), Error> {
        self.elapsed += self.timestep;
        let (action, targets) = &self.actions[self.current];
        let fraction = if self.duration == 0.0 {
            1.0
        } else {
            (self.elapsed / self.duration).min(1.0)
        };
        for (id, target) in targets {
            self.controls.insert(
                id.clone(),
                self.starts[id] + (target - self.starts[id]) * fraction,
            );
        }
        let feedback = physics.step(&self.controls)?;
        self.validate_feedback(&feedback)?;
        if (feedback.time_s - self.feedback.time_s - self.timestep).abs() > 1e-7 {
            return Err(fail("Physics clock did not advance exactly one step"));
        }
        self.feedback = feedback;
        let c = &action.completion;
        let matches = fraction >= 1.0
            && (!c.positions
                || targets
                    .iter()
                    .all(|(id, v)| (self.feedback.positions[id] - v).abs() <= c.tolerance))
            && c.conditions.iter().all(|p| {
                self.feedback
                    .observations
                    .get(&p.observation)
                    .is_some_and(|v| match p.operator.as_str() {
                        "gte" => *v >= p.value,
                        "lte" => *v <= p.value,
                        "gt" => *v > p.value,
                        "lt" => *v < p.value,
                        "eq" => *v == p.value,
                        _ => false,
                    })
            });
        if !matches {
            self.satisfied = None;
        } else {
            let since = *self.satisfied.get_or_insert(self.feedback.time_s);
            if self.feedback.time_s - since + 1e-9 >= c.dwell_s {
                self.receipts.push(json!({"action_id":action.action_id,"status":"completed","time_s":self.feedback.time_s,"positions":self.feedback.positions,"observations":self.feedback.observations,"dwell_s":self.feedback.time_s-since}));
                self.current += 1;
                if self.current == self.actions.len() {
                    self.status = "completed".into();
                } else {
                    self.begin();
                }
                return Ok(());
            }
        }
        if self.elapsed >= c.timeout_s {
            return Err(fail(
                "Action timed out without satisfying physical completion conditions",
            ));
        }
        Ok(())
    }
    /// Last validated feedback, unavailable after a terminal fault because the engine may have advanced.
    pub fn observation_feedback(&self) -> Result<&Feedback, Error> {
        if self.status == "faulted" {
            return Err(fail("Current physics feedback unavailable after fault"));
        }
        Ok(&self.feedback)
    }
    /// Immutable execution report. Display code cannot advance or mutate it.
    pub fn snapshot(&self) -> Value {
        json!({"status":self.status,"action_index":self.current,"action_count":self.actions.len(),"feedback":self.feedback,"receipts":self.receipts,"error":self.error})
    }
}
