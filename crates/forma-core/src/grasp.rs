//! Read-only, model-independent screening of a proposed grasp closure.
//! Hosts provide collision samples from disposable engine state; this module
//! owns validation, sampling bounds, contact interpretation and classification.
use crate::{
    execution::{BilateralContact, Execution},
    observation::ObservationRequest,
    Error,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

fn fail(message: &str) -> Error {
    Error::new("GRASP_FEASIBILITY", "preview", message)
}

/// Agent-proposed grasp pose and package-declared opening/closing commands.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GraspGoal {
    /// Identity of the last explicitly observed runtime.
    pub epoch: String,
    /// Revision of the last explicitly observed runtime.
    pub expected_revision: u64,
    /// Authorized scene instance to evaluate.
    pub object_id: String,
    /// Desired TCP position, in scene-world meters.
    pub position_scene_m: [f64; 3],
    /// Desired tool Z unit vector in scene coordinates, if constrained.
    pub tool_z_scene: Option<[f64; 3]>,
    /// Authorized opening action.
    pub open_action_id: String,
    /// Opening parameters in declared package units.
    pub open_parameters: BTreeMap<String, f64>,
    /// Authorized bilateral-contact closing action.
    pub close_action_id: String,
    /// Closing parameters in declared package units.
    pub close_parameters: BTreeMap<String, f64>,
    /// Include an isolated dynamic preview of opening, reaching, and closing.
    #[serde(default)]
    pub dynamic: bool,
}

/// One collision point measured from a frozen-world kinematic probe.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ContactSample {
    /// Native geometry names, in either order.
    pub geoms: [String; 2],
    /// Compiled native body names corresponding to geometry names.
    pub bodies: [String; 2],
    /// Signed distance in meters; negative is overlap.
    pub distance_m: f64,
}

/// Bounded collision snapshot supplied by a trusted host.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CollisionSample {
    /// Compiled bodies in the controlled robot mechanism, including non-jaw links.
    #[serde(default)]
    pub robot_bodies: BTreeSet<String>,
    /// True only when all engine contacts are represented and finite.
    pub complete: bool,
    /// Engine collision points, not bounding-box approximations.
    pub contacts: Vec<ContactSample>,
}

/// Authorized closure preview, independent of host physics implementation.
pub struct Preview {
    object: String,
    jaws: [BTreeSet<String>; 2],
    opening: BTreeMap<String, f64>,
    closing: BTreeMap<String, f64>,
    limit_mm: f64,
    steps: usize,
    geoms: BTreeSet<String>,
    robot_bodies: BTreeSet<String>,
}

/// Resolve and validate a proposed grasp against the existing package and scope.
pub fn prepare(
    execution: &Execution,
    config: &Value,
    request: &ObservationRequest,
    goal: &GraspGoal,
) -> Result<Preview, Error> {
    let capabilities = execution.interactive_capabilities()?;
    if capabilities["epoch"] != goal.epoch
        || capabilities["runtime_revision"].as_u64() != Some(goal.expected_revision)
        || execution.snapshot()["status"] != "waiting_for_action"
    {
        return Err(fail("Stale grasp query or runtime not idle"));
    }
    let object = request
        .scope
        .bodies
        .get(&goal.object_id)
        .ok_or_else(|| fail("Object outside authorized scope"))?
        .clone();
    let close = capabilities["actions"]
        .as_array()
        .and_then(|a| a.iter().find(|a| a["action_id"] == goal.close_action_id))
        .ok_or_else(|| fail("Closing action not authorized"))?;
    if close["handler"] != "grip" {
        return Err(fail("Closing action requires bilateral contact contract"));
    }
    let contract: BilateralContact =
        serde_json::from_value(close["completion"]["bilateral"].clone())
            .map_err(|_| fail("Closing action has no generic bilateral contact contract"))?;
    if !contract.objects.contains(&object) {
        return Err(fail("Object not an eligible gripper participant"));
    }
    let opening = execution.preview_action(
        &goal.open_action_id,
        goal.open_parameters.clone(),
        &request.scope.gripper_axes,
    )?;
    let closing = execution.preview_action(
        &goal.close_action_id,
        goal.close_parameters.clone(),
        &request.scope.gripper_axes,
    )?;
    if opening.keys().ne(closing.keys()) || opening == closing {
        return Err(fail(
            "Opening and closing must span the same gripper axes with different targets",
        ));
    }
    let limit_mm = config["physical_limits"]["penetration_mm"]
        .as_f64()
        .filter(|v| v.is_finite() && *v > 0.0)
        .ok_or_else(|| fail("Missing finite positive physical penetration limit"))?;
    // Sample resolution depends on declared angular/linear travel, not robot identity.
    let axes = config["definition"]["axes"]
        .as_array()
        .ok_or_else(|| fail("Missing axis definitions"))?;
    let mut steps = 1usize;
    for (id, start) in &opening {
        let axis = axes
            .iter()
            .find(|a| a["axis_id"] == *id)
            .ok_or_else(|| fail("Missing gripper axis"))?;
        let increment = match axis["unit"].as_str() {
            Some("degree") => 0.5,
            Some("mm") => 0.25,
            _ => return Err(fail("Unsupported gripper axis unit")),
        };
        let count = ((closing[id] - start).abs() / increment).ceil();
        if !count.is_finite() || count > 512.0 {
            return Err(fail("Closure exceeds bounded preview sampling range"));
        }
        steps = steps.max(count as usize);
    }
    // All compiled bodies belonging to the controlled mechanism are supplied by the
    // host during sampling; the core always recognizes the declared jaws.
    Ok(Preview {
        object,
        jaws: contract
            .jaw_groups
            .clone()
            .map(|names| names.into_iter().collect()),
        opening,
        closing,
        limit_mm,
        steps,
        geoms: request.scope.geoms.clone(),
        robot_bodies: contract.jaw_groups.iter().flatten().cloned().collect(),
    })
}

fn pair_record(sample: &ContactSample, index: usize, geoms: &BTreeSet<String>) -> Value {
    let visible = sample.geoms.iter().all(|g| geoms.contains(g));
    let mut names = sample.geoms.clone();
    names.sort();
    json!({
        "sample_index":index,
        "geometry_pair":if visible {Some(names)} else {None},
        "geometry_pair_withheld":!visible,
        "distance_m":sample.distance_m,
        "penetration_mm":(-sample.distance_m*1000.0).max(0.0)
    })
}

/// Screen an IK-resolved pose and a closure sweep using compiled collision
/// contacts from frozen object poses. This is not a dynamic grasp certificate.
pub fn screen(
    preview: &Preview,
    arm_targets: &BTreeMap<String, f64>,
    mut probe: impl FnMut(&BTreeMap<String, f64>) -> Result<CollisionSample, Error>,
) -> Result<Value, Error> {
    let mut max_depth = 0.0_f64;
    let mut complete = true;
    let mut samples = 0usize;
    let mut first_bilateral = None;
    let mut first_collision = None;
    let mut first_excess = None;
    let mut sides_seen = [false; 2];
    let mut last_sides = [false; 2];
    let mut object_environment_overlap = 0.0_f64;
    let mut open_target_overlap = false;
    for index in 0..=preview.steps {
        let fraction = index as f64 / preview.steps as f64;
        let mut targets = arm_targets.clone();
        for (axis, start) in &preview.opening {
            if targets
                .insert(
                    axis.clone(),
                    start + (preview.closing[axis] - start) * fraction,
                )
                .is_some()
            {
                return Err(fail("Cartesian and gripper axes overlap"));
            }
        }
        let result = probe(&targets)?;
        samples += 1;
        complete &= result.complete;
        let mut sides = [false; 2];
        for contact in &result.contacts {
            if !contact.distance_m.is_finite() {
                complete = false;
                continue;
            }
            let depth = (-contact.distance_m * 1000.0).max(0.0);
            max_depth = max_depth.max(depth);
            if depth > preview.limit_mm && first_excess.is_none() {
                first_excess = Some(pair_record(contact, index, &preview.geoms));
            }
            let obj_side = contact.bodies.iter().position(|b| b == &preview.object);
            let mut intended = false;
            if let Some(side) = obj_side {
                let other = &contact.bodies[1 - side];
                for (jaw, group) in preview.jaws.iter().enumerate() {
                    if group.contains(other) {
                        intended = true;
                        // Require actual touching/overlap, not just a collision-margin point.
                        if contact.distance_m <= 0.0 {
                            sides[jaw] = true;
                            if index == 0 && depth > 0.0 {
                                open_target_overlap = true;
                            }
                        }
                    }
                }
                if !intended {
                    object_environment_overlap = object_environment_overlap.max(depth);
                }
            }
            // Any robot/non-target overlap in the proposed configuration is
            // evidence of geometric interference, even below the hard guard.
            // Existing resting contacts are not treated as robot interference.
            let jaw_involved = contact
                .bodies
                .iter()
                .any(|b| preview.robot_bodies.contains(b) || result.robot_bodies.contains(b));
            if jaw_involved && !intended && depth > 0.0 && first_collision.is_none() {
                first_collision = Some(pair_record(contact, index, &preview.geoms));
            }
        }
        for i in 0..2 {
            sides_seen[i] |= sides[i];
        }
        last_sides = sides;
        if sides.iter().all(|v| *v) && first_bilateral.is_none() {
            first_bilateral = Some(fraction);
        }
        // Once both jaws intersect the frozen object, continued prescribed
        // closure is not physically representative: in reality servo forces
        // and object motion determine the next state. Stop at first contact.
        if first_excess.is_some() || first_collision.is_some() || first_bilateral.is_some() {
            break;
        }
    }
    let status = if !complete {
        "indeterminate"
    } else if first_excess.is_some() || first_collision.is_some() || open_target_overlap {
        "geometric_interference"
    } else if first_bilateral.is_some() {
        "bilateral_geometry_candidate"
    } else {
        "no_bilateral_contact_found"
    };
    Ok(json!({
        "status":status,"executed":false,"path_verified":false,"dynamic_grasp_verified":false,
        "sampling":"frozen_world_kinematic_closure",
        "samples":samples,"maximum_samples":preview.steps+1,
        "contact_telemetry_complete":complete,
        "maximum_sampled_penetration_mm":max_depth,"penetration_limit_mm":preview.limit_mm,
        "first_excess":first_excess,"first_robot_interference":first_collision,
        "open_pose_target_overlap":open_target_overlap,
        "object_environment_overlap_mm":object_environment_overlap,
        "sides_seen":sides_seen,"last_sample_sides":last_sides,
        "first_bilateral_fraction":first_bilateral,
        "limitations":["object poses frozen","no dynamics or force prediction","no approach trajectory validation","first bilateral overlap is a candidate, not a stable grasp"]
    }))
}

// A simulated-time bound alone is not a work bound for very small timesteps.
struct Bounded<'a, P> {
    inner: &'a mut P,
    calls: usize,
    exhausted: bool,
}
impl<P: crate::execution::Physics> crate::execution::Physics for Bounded<'_, P> {
    fn step(
        &mut self,
        controls: &BTreeMap<String, f64>,
    ) -> Result<crate::execution::Feedback, Error> {
        if self.calls >= 10_000 {
            self.exhausted = true;
            return Err(Error::new(
                "PREVIEW_BUDGET",
                "scratch",
                "Physics step budget exhausted",
            ));
        }
        self.calls += 1;
        self.inner.step(controls)
    }
}

/// Evaluate the exact immediate close, without inserting an opening or arm motion.
/// The caller supplies an isolated copy of the engine at this revision. The
/// returned report is diagnostic only and must never serve as a reusable permit.
pub fn immediate_closure<P: crate::execution::Physics>(
    execution: &Execution,
    request: &ObservationRequest,
    action: &crate::execution::ActionRequest,
    physics: &mut P,
    geometry_bodies: &BTreeMap<String, String>,
) -> Result<Value, Error> {
    let mut fork = execution.fork_preview()?;
    fork.dispatch_gripper(action.clone(), &request.scope.gripper_axes)?;
    let mut bounded = Bounded {
        inner: physics,
        calls: 0,
        exhausted: false,
    };
    let start = fork.time_s();
    for _ in 0..750 {
        if !fork.is_running()
            || fork.time_s() - start >= 15.0 - 0.02
            || fork.advance(0.02, &mut bounded).is_err()
        {
            break;
        }
    }
    let snapshot = fork.snapshot();
    let receipt = &snapshot["requests"][0];
    let diagnostic = fork.scoped_fault_diagnostic_with_bodies(
        &request.scope.geoms,
        &request.scope.bodies,
        geometry_bodies,
    );
    let status = if bounded.exhausted || fork.is_running() {
        "preview_budget_exhausted"
    } else if diagnostic.is_some() {
        "predicted_physical_fault"
    } else if receipt["status"] != "completed" || receipt["feedback_valid"] != true {
        "preview_action_not_completed"
    } else if receipt["closure_measurements"]["force_telemetry_complete"] != true {
        "incomplete_contact_telemetry"
    } else {
        "completed_candidate_closure"
    };
    Ok(json!({"status":status,"preview_only":true,"executed":false,
        "action":action,"physics_steps":bounded.calls,"fault_diagnostic":diagnostic,
        "closure_measurements":receipt["closure_measurements"]}))
}

/// Simulate only the explicitly requested opening, reaching, and closing in a
/// disposable physics fork. Uses the canonical scheduler, never a new controller.
/// This is conditional on the current scene and proposal; it does not certify
/// lift, retention, release, a collision-free path or real-world success.
pub fn dynamic_preview<P: crate::execution::Physics>(
    execution: &Execution,
    config: &Value,
    request: &ObservationRequest,
    goal: &GraspGoal,
    arm_targets: &BTreeMap<String, f64>,
    physics: &mut P,
    geometry_bodies: &BTreeMap<String, String>,
) -> Result<Value, Error> {
    let mut bounded = Bounded {
        inner: physics,
        calls: 0,
        exhausted: false,
    };
    prepare(execution, config, request, goal)?;
    let mut fork = execution.fork_preview()?;
    let caps = fork.interactive_capabilities()?;
    let arm_id = config["cartesian"]["action_id"]
        .as_str()
        .ok_or_else(|| fail("Missing Cartesian action"))?;
    let arm = caps["actions"]
        .as_array()
        .and_then(|a| a.iter().find(|a| a["action_id"] == arm_id))
        .ok_or_else(|| fail("Cartesian action not authorized"))?;
    let defs = arm["parameters"]
        .as_object()
        .ok_or_else(|| fail("Missing Cartesian parameters"))?;
    if defs.len() != arm_targets.len()
        || arm["fixed_targets"]
            .as_object()
            .is_none_or(|v| !v.is_empty())
    {
        return Err(fail(
            "Cartesian action does not exactly map to preview axes",
        ));
    }
    let mut parameters = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for (name, def) in defs {
        let axis = def["axis_id"]
            .as_str()
            .ok_or_else(|| fail("Missing Cartesian parameter axis"))?;
        if !seen.insert(axis)
            || !request.scope.axes.contains(axis)
            || request.scope.gripper_axes.contains(axis)
        {
            return Err(fail("Unauthorized or duplicate Cartesian preview axis"));
        }
        parameters.insert(
            name.clone(),
            *arm_targets
                .get(axis)
                .ok_or_else(|| fail("Missing solved target"))?,
        );
    }
    let steps = [
        (
            "opening",
            goal.open_action_id.clone(),
            goal.open_parameters.clone(),
        ),
        ("reaching", arm_id.to_owned(), parameters),
        (
            "closing",
            goal.close_action_id.clone(),
            goal.close_parameters.clone(),
        ),
    ];
    let start = fork.time_s();
    let mut stages = Vec::new();
    // Bound both simulated time and step count. Never block on an unbounded forecast.
    let max_sim_seconds = 15.0;
    let max_batches = 750;
    let mut batches = 0;
    let object = &request.scope.bodies[&goal.object_id];
    let mut status = "completed_candidate_closure";
    for (index, (stage, action_id, parameters)) in steps.into_iter().enumerate() {
        let revision = fork.interactive_capabilities()?["runtime_revision"]
            .as_u64()
            .ok_or_else(|| fail("Missing preview revision"))?;
        let id = format!("preview-{index}");
        let invocation = crate::execution::ActionRequest {
            request_id: id.clone(),
            epoch: goal.epoch.clone(),
            expected_revision: revision,
            action_id,
            parameters,
        };
        // Opening and closing have already been checked against the gripper scope.
        fork.dispatch(invocation)?;
        while fork.is_running()
            && batches < max_batches
            && fork.time_s() - start < max_sim_seconds - 0.02
        {
            batches += 1;
            if fork.advance(0.02, &mut bounded).is_err() {
                break;
            }
        }
        let snapshot = fork.snapshot();
        let receipt = snapshot["requests"]
            .as_array()
            .and_then(|a| a.iter().find(|r| r["request_id"] == id));
        let receipt_status = receipt
            .and_then(|r| r["status"].as_str())
            .unwrap_or("unknown");
        let matched_object = snapshot["receipts"]
            .as_array()
            .and_then(|r| r.last())
            .and_then(|r| r["contact_object"].as_str())
            == Some(object.as_str());
        let incomplete = bounded.exhausted || fork.is_running();
        let fault = if incomplete {
            None
        } else {
            fork.scoped_fault_diagnostic_with_bodies(
                &request.scope.geoms,
                &request.scope.bodies,
                geometry_bodies,
            )
        };
        let physical_fault = fault.is_some();
        stages.push(json!({"stage":stage,"status":if incomplete {"preview_budget_exhausted"} else {receipt_status},"preview_time_s":fork.time_s()-start,
            "target_contact_completed":stage=="closing" && receipt_status=="completed" && matched_object,
            "closure_measurements":receipt.and_then(|r|r.get("closure_measurements")),
            "contact_control":receipt.and_then(|r|r.get("contact_control")),
            "fault_diagnostic":fault}));
        if incomplete {
            status = "preview_budget_exhausted";
            break;
        }
        if receipt_status == "faulted" {
            // A controller deadline can stop a valid-state run without a
            // rejected physics sample. Do not invent a physical collision.
            status = if physical_fault {
                "predicted_physical_fault"
            } else {
                "preview_action_not_completed"
            };
            break;
        }
        if receipt_status != "completed" {
            status = "preview_action_not_completed";
            break;
        }
        if stage == "closing" && !matched_object {
            status = "target_contact_not_established";
        }
    }
    Ok(json!({
        "status":status,"executed":false,"preview_only":true,"live_state_changed":false,
        "simulated_seconds":fork.time_s()-start,"batches":batches,"maximum_batches":max_batches,
        "maximum_simulated_seconds":max_sim_seconds,"stages":stages,
        "physics_steps":bounded.calls,"maximum_physics_steps":10000,
        "dynamic_grasp_verified":false,"path_verified":false,
        "limitations":["conditional isolated simulation","no lift or retention test","not a collision-free path or real-world certificate"]
    }))
}
