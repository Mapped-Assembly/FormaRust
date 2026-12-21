//! Bounded advisory trajectory forecasts using the existing execution scheduler.
use crate::{
    execution::{ActionRequest, Execution, Feedback, Physics},
    observation::ObservationRequest,
    Error,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

fn fail(message: &str) -> Error {
    Error::new("TRAJECTORY_FEASIBILITY", "preview", message)
}

/// Revision-bound proposal of one existing package motion or a Cartesian goal.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TrajectoryGoal {
    /// Trusted runtime epoch.
    pub epoch: String,
    /// Revision of the starting observation.
    pub expected_revision: u64,
    /// Authorized package movement action.
    pub action_id: String,
    /// Package parameters in their declared units.
    #[serde(default)]
    pub parameters: BTreeMap<String, f64>,
    /// Optional Cartesian endpoint in scene meters; mutually exclusive with parameters.
    pub position_scene_m: Option<[f64; 3]>,
    /// Optional tool-local Z direction in scene coordinates.
    pub tool_z_scene: Option<[f64; 3]>,
}

/// Check the live identity and validate the proposal before any scratch work.
pub fn validate_goal(
    execution: &Execution,
    config: &Value,
    request: &ObservationRequest,
    goal: &TrajectoryGoal,
) -> Result<(), Error> {
    let caps = execution.interactive_capabilities()?;
    if caps["epoch"] != goal.epoch
        || caps["runtime_revision"].as_u64() != Some(goal.expected_revision)
        || execution.snapshot()["status"] != "waiting_for_action"
    {
        return Err(fail("Stale trajectory query or runtime not idle"));
    }
    let action = caps["actions"]
        .as_array()
        .and_then(|a| a.iter().find(|a| a["action_id"] == goal.action_id))
        .ok_or_else(|| fail("Movement action not authorized"))?;
    if action["handler"] != "move" || action["completion"]["positions"] != true {
        return Err(fail(
            "Trajectory preview requires a position-completed movement action",
        ));
    }
    if goal.position_scene_m.is_some() {
        if !goal.parameters.is_empty()
            || config["cartesian"]["action_id"] != goal.action_id
            || request.scope.tcp_site.is_none()
        {
            return Err(fail("Invalid or unauthorized Cartesian proposal"));
        }
    } else if goal.tool_z_scene.is_some() {
        return Err(fail("Tool direction requires a Cartesian endpoint"));
    }
    Ok(())
}

/// Convert shared IK targets into the package action's parameter map.
pub fn resolve_parameters(
    execution: &Execution,
    config: &Value,
    request: &ObservationRequest,
    goal: &TrajectoryGoal,
    solved: Option<&Value>,
) -> Result<BTreeMap<String, f64>, Error> {
    validate_goal(execution, config, request, goal)?;
    let mut parameters = goal.parameters.clone();
    if goal.position_scene_m.is_some() {
        let caps = execution.interactive_capabilities()?;
        let action = caps["actions"]
            .as_array()
            .and_then(|a| a.iter().find(|a| a["action_id"] == goal.action_id))
            .ok_or_else(|| fail("Missing Cartesian action"))?;
        let defs = action["parameters"]
            .as_object()
            .ok_or_else(|| fail("Missing Cartesian parameters"))?;
        let targets = solved
            .and_then(|v| v["targets"].as_object())
            .ok_or_else(|| fail("Missing solved targets"))?;
        if defs.len() != targets.len()
            || action["fixed_targets"]
                .as_object()
                .is_none_or(|v| !v.is_empty())
        {
            return Err(fail("Cartesian action does not exactly map to solved axes"));
        }
        let mut seen = BTreeSet::new();
        for (name, def) in defs {
            let axis = def["axis_id"]
                .as_str()
                .ok_or_else(|| fail("Missing axis mapping"))?;
            if !seen.insert(axis) {
                return Err(fail("Duplicate Cartesian axis"));
            }
            parameters.insert(
                name.clone(),
                targets
                    .get(axis)
                    .and_then(Value::as_f64)
                    .ok_or_else(|| fail("Missing solved axis"))?,
            );
        }
    }
    let axes = request
        .scope
        .axes
        .difference(&request.scope.gripper_axes)
        .cloned()
        .collect();
    execution.preview_action(&goal.action_id, parameters.clone(), &axes)?;
    Ok(parameters)
}

// An engine contact is not automatically an undesired collision. Report new
// positive-force pairs and newly penetrated pairs as reviewable evidence; do
// not infer contact intent or ignore initial support contacts in hard guards.
pub(crate) fn pairs(feedback: &Feedback) -> (BTreeMap<[String; 2], (f64, f64)>, bool) {
    let mut result = BTreeMap::<[String; 2], (f64, f64)>::new();
    let mut complete = feedback.observations.get("contact_pairs_complete") == Some(&1.0)
        && feedback.observations.get("penetration_pairs_complete") == Some(&1.0);
    for (key, value) in &feedback.observations {
        let (encoded, depth) = if let Some(v) = key.strip_prefix("contact:") {
            (v, false)
        } else if let Some(v) = key.strip_prefix("penetration_pair_mm:") {
            (v, true)
        } else {
            continue;
        };
        let Ok(pair) = serde_json::from_str::<[String; 2]>(encoded) else {
            complete = false;
            continue;
        };
        if !value.is_finite() || *value < 0.0 || pair[0] > pair[1] {
            complete = false;
            continue;
        }
        let item = result.entry(pair).or_default();
        if depth {
            item.1 = *value;
        } else {
            item.0 = *value;
        }
    }
    (result, complete)
}

pub(crate) const MAX_STEPS: usize = 10_000;
const MAX_SECONDS: f64 = 15.0;

#[derive(Clone, Copy, Default)]
struct PairEvidence {
    unloaded: bool,
    first_s: f64,
    peak_force_n: f64,
    peak_penetration_mm: f64,
    initial_force_n: f64,
    initial_penetration_mm: f64,
}

impl PairEvidence {
    fn sample(&mut self, force: f64, depth: f64) {
        self.peak_force_n = self.peak_force_n.max(force);
        self.peak_penetration_mm = self.peak_penetration_mm.max(depth);
    }
}

struct Monitor<'a, P> {
    inner: &'a mut P,
    initial: BTreeMap<[String; 2], PairEvidence>,
    evidence: BTreeMap<[String; 2], PairEvidence>,
    complete: bool,
    truncated: bool,
    calls: usize,
    exhausted: bool,
    start_s: f64,
    peak_depth: f64,
}
impl<P: Physics> Physics for Monitor<'_, P> {
    fn step(&mut self, controls: &BTreeMap<String, f64>) -> Result<Feedback, Error> {
        if self.calls >= MAX_STEPS {
            self.exhausted = true;
            return Err(fail("Trajectory preview step budget exhausted"));
        }
        self.calls += 1;
        let f = self.inner.step(controls)?;
        let (observed, complete) = pairs(&f);
        self.complete &= complete;
        if let Some(depth) = f
            .observations
            .get("max_penetration_mm")
            .filter(|v| v.is_finite() && **v >= 0.0)
        {
            self.peak_depth = self.peak_depth.max(*depth);
        } else {
            self.complete = false;
        }
        // Once an initial support unloads, a later impact is a new contact
        // even if it is shallower than the original indentation.
        for (pair, baseline) in &mut self.initial {
            if observed.get(pair).is_none_or(|(force, _)| *force == 0.0) {
                baseline.unloaded = true;
            }
        }
        for (pair, (force, depth)) in observed {
            // The change threshold selects pairs, never the samples used for peaks.
            if let Some(item) = self.evidence.get_mut(&pair) {
                item.sample(force, depth);
                continue;
            }
            // A support pair can reach peak force before its first depth increase.
            let mut new_pair = PairEvidence::default();
            let item = self.initial.get_mut(&pair).unwrap_or(&mut new_pair);
            item.sample(force, depth);
            let new_contact = force > 0.0 && (item.initial_force_n == 0.0 || item.unloaded);
            if !new_contact && depth <= item.initial_penetration_mm + 1e-6 {
                continue;
            }
            if self.evidence.len() >= 256 {
                self.truncated = true;
                continue;
            }
            item.first_s = f.time_s - self.start_s;
            self.evidence.insert(pair, *item);
        }
        Ok(f)
    }
}

/// Forecast one exact authorized movement on a disposable full-state copy.
/// Samples use ordinary physics steps and the existing scheduler/guards.
/// New contacts are advisory evidence, not an inferred collision policy.
pub fn preview<P: Physics>(
    execution: &Execution,
    config: &Value,
    request: &ObservationRequest,
    goal: &TrajectoryGoal,
    solved: Option<&Value>,
    physics: &mut P,
    geometry_bodies: &BTreeMap<String, String>,
) -> Result<Value, Error> {
    let parameters = resolve_parameters(execution, config, request, goal, solved)?;
    let (mut result, _) = simulate(
        execution,
        request,
        goal,
        parameters,
        physics,
        geometry_bodies,
        MAX_STEPS,
    )?;
    result["ik"] = json!(solved);
    Ok(result)
}

// Called only with resolved, authorized movement parameters. Return the stepped
// scheduler so later legs use the same instant as the candidate's physics copy.
pub(crate) fn simulate<P: Physics>(
    execution: &Execution,
    request: &ObservationRequest,
    goal: &TrajectoryGoal,
    parameters: BTreeMap<String, f64>,
    physics: &mut P,
    geometry_bodies: &BTreeMap<String, String>,
    step_limit: usize,
) -> Result<(Value, Execution), Error> {
    let initial_feedback = execution.observation_feedback()?;
    let (initial, complete) = pairs(initial_feedback);
    let start = execution.time_s();
    let mut monitor = Monitor {
        inner: physics,
        initial: initial
            .into_iter()
            .map(|(pair, (initial_force_n, initial_penetration_mm))| {
                let item = PairEvidence {
                    initial_force_n,
                    initial_penetration_mm,
                    ..Default::default()
                };
                (pair, item)
            })
            .collect(),
        evidence: BTreeMap::new(),
        complete,
        truncated: false,
        calls: 0,
        exhausted: false,
        start_s: start,
        peak_depth: initial_feedback
            .observations
            .get("max_penetration_mm")
            .copied()
            .unwrap_or(0.0),
    };
    let mut fork = execution.fork_preview()?;
    let holding_at_start = fork.grasp_hold_report().is_some();
    fork.dispatch(ActionRequest {
        request_id: "trajectory-preview".into(),
        epoch: goal.epoch.clone(),
        expected_revision: goal.expected_revision,
        action_id: goal.action_id.clone(),
        parameters: parameters.clone(),
    })?;
    let mut loss = fork
        .grasp_hold_report()
        .is_some_and(|h| h["loss_latched"] == true);
    let dt = fork.timestep_s();
    // Observe hold state after every accepted sample, not just a display batch.
    while fork.is_running()
        && monitor.calls < step_limit
        && fork.time_s() - start + dt <= MAX_SECONDS + 1e-9
    {
        if fork.advance(dt, &mut monitor).is_err() {
            break;
        }
        loss |= fork
            .grasp_hold_report()
            .is_some_and(|h| h["loss_latched"] == true);
    }
    let snapshot = fork.snapshot();
    let receipt = snapshot["requests"].as_array().and_then(|a| a.first());
    // A bounded prefix has no terminal action receipt. A real fault or completion
    // on the last permitted sample still wins because the fork has stopped.
    let exhausted = monitor.exhausted || fork.is_running();
    let receipt_status = receipt
        .filter(|_| !exhausted)
        .and_then(|r| r["status"].as_str())
        .unwrap_or("unknown");
    let fault = if exhausted {
        None
    } else {
        fork.scoped_fault_diagnostic_with_bodies(
            &request.scope.geoms,
            &request.scope.bodies,
            geometry_bodies,
        )
    };
    let status = if exhausted {
        "preview_budget_exhausted"
    } else if fault.is_some() {
        "predicted_physical_fault"
    } else if receipt_status == "faulted" {
        "predicted_controller_fault"
    } else if loss {
        "predicted_grasp_loss"
    } else if receipt_status != "completed" {
        "preview_action_not_completed"
    } else if !monitor.complete || monitor.truncated {
        "indeterminate_contact_telemetry"
    } else if !monitor.evidence.is_empty() {
        "completed_with_contact_changes"
    } else {
        "completed_without_observed_contact_changes"
    };
    let mut evidence = Vec::new();
    let mut withheld = 0usize;
    for (pair, item) in &monitor.evidence {
        if !pair.iter().all(|g| request.scope.geoms.contains(g)) {
            withheld += 1;
            continue;
        }
        let bodies: Vec<Option<&String>> = pair
            .iter()
            .map(|g| {
                let body = geometry_bodies.get(g)?;
                request
                    .scope
                    .bodies
                    .iter()
                    .find_map(|(id, native)| (native == body).then_some(id))
            })
            .collect();
        evidence.push(json!({"geometry_pair":pair,"scoped_body_pair":bodies,
            "first_sample_s":item.first_s,"initial_force_n":item.initial_force_n,
            "initial_penetration_mm":item.initial_penetration_mm,
            "peak_sampled_force_n":item.peak_force_n,"peak_sampled_penetration_mm":item.peak_penetration_mm}));
    }
    evidence.sort_by(|a, b| {
        a["first_sample_s"]
            .as_f64()
            .unwrap_or_default()
            .total_cmp(&b["first_sample_s"].as_f64().unwrap_or_default())
    });
    let count = evidence.len();
    evidence.truncate(32);
    let result = json!({
        "status":status,"epoch":goal.epoch,"runtime_revision":goal.expected_revision,
        "executed":false,"preview_only":true,"path_verified":false,
        "resolved_parameters":parameters,
        "simulated_seconds":fork.time_s()-start,"physics_steps":monitor.calls,
        "maximum_physics_steps":step_limit,"maximum_simulated_seconds":MAX_SECONDS,
        "receipt_status":receipt_status,"fault_diagnostic":fault,
        "holding_at_start":holding_at_start,"predicted_grasp_loss":loss,
        "grasp_hold":fork.grasp_hold_report(),
        "peak_sampled_penetration_mm":monitor.peak_depth,
        "contact_telemetry_complete":monitor.complete,
        "contact_evidence_truncated":monitor.truncated||count>32,
        "withheld_pair_count":withheld,"contact_changes":evidence,
        "limitations":["exact proposed scheduler motion only","discrete samples, not continuous collision clearance","contact intent not inferred","no alternative path planning or hardware safety guarantee"]
    });
    Ok((result, fork))
}
