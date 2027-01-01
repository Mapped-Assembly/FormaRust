//! Explicit scene initialization and bounded, read-only motion search.
use crate::{
    execution::{Execution, Physics},
    observation::ObservationRequest,
    trajectory::{self, TrajectoryGoal},
    Error,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

type Targets = BTreeMap<String, f64>;
const MAX_ROUTES: usize = 7;
const MAX_STEPS: usize = 30_000;

fn fail(message: &str) -> Error {
    Error::new("TRAJECTORY_PLANNING", "plan", message)
}

/// Establish a measured baseline for a stationary scene, once at startup.
/// This advances live physics. It is never called implicitly by a preview.
pub fn settle<P: Physics>(
    execution: &mut Execution,
    epoch: &str,
    revision: u64,
    scope: &BTreeSet<String>,
    physics: &mut P,
    mut record: impl FnMut(&Execution) -> Result<(), Error>,
) -> Result<Value, Error> {
    let caps = execution.interactive_capabilities()?;
    if revision != 0 || caps["runtime_revision"] != revision || caps["epoch"] != epoch {
        return Err(fail("Settling requires a fresh runtime identity"));
    }
    let dt = execution.timestep_s();
    let steps = (1.0 / dt).floor() as usize;
    if !(1..=10_000).contains(&steps) {
        return Err(fail("Initialization exceeds the physics step budget"));
    }
    let start = execution.time_s();
    let bodies: Vec<_> = execution
        .observation_feedback()?
        .observations
        .keys()
        .filter(|k| k.starts_with("body:"))
        .filter_map(|k| k.strip_suffix(":x_mm"))
        .map(|b| {
            (
                format!("{b}:linear_speed_m_s"),
                format!("{b}:angular_speed_rad_s"),
            )
        })
        .collect();
    let mut previous = BTreeSet::new();
    let mut quiet = 0;
    let batch = (0.02 / dt).floor().max(1.0) as usize;
    for step in 1..=steps {
        // Use the ordinary idle path, including guards, faults and revisions.
        execution.wait_ticks(1, physics)?;
        let feedback = execution.observation_feedback()?;
        let (pairs, complete) = trajectory::pairs(feedback);
        let loaded: BTreeSet<_> = pairs
            .into_iter()
            .filter(|(_, (force, _))| *force > 0.0)
            .map(|(key, _)| key)
            .collect();
        let slow = |key: &String, limit| {
            feedback
                .observations
                .get(key)
                .is_some_and(|v| (0.0..=limit).contains(v))
        };
        let still =
            !bodies.is_empty() && bodies.iter().all(|(v, w)| slow(v, 0.001) && slow(w, 0.01));
        if complete && still && loaded == previous {
            quiet += 1;
        } else {
            quiet = 0;
        }
        previous = loaded;
        if step % batch == 0 || step == steps {
            record(execution)?;
        }
    }
    let steady_s = quiet as f64 * dt;
    let settled = steady_s >= 0.1;
    // A persistent load is a support candidate, never a collision exemption.
    // All future changes are checked against fresh observations by the planner.
    let visible: Vec<_> = previous
        .iter()
        .filter(|p| settled && p.iter().all(|g| scope.contains(g)))
        .collect();
    Ok(json!({
        "status":if settled {"settled"} else {"settling_inconclusive"},
        "epoch":epoch,"runtime_revision":execution.interactive_capabilities()?["runtime_revision"],
        "physics_steps":steps,"elapsed_s":execution.time_s()-start,"steady_s":steady_s,
        "controls_maintained":true,"support_candidates":visible
    }))
}

// Try a direct move, then axis-aligned turns and parallel offsets. Normalize by
// each parameter's declared range so mixed angular/linear units are comparable.
fn routes(
    execution: &Execution,
    goal: &TrajectoryGoal,
    target: &Targets,
) -> Result<Vec<Vec<Targets>>, Error> {
    let mut paths = vec![vec![target.clone()]];
    let caps = execution.interactive_capabilities()?;
    let action = caps["actions"]
        .as_array()
        .and_then(|a| a.iter().find(|v| v["action_id"] == goal.action_id))
        .ok_or_else(|| fail("Missing movement capability"))?;
    if target.len() < 2 || action["fixed_targets"] != json!({}) {
        return Ok(paths);
    }
    let feedback = execution.observation_feedback()?;
    let mut start = Targets::new();
    let mut ranges = Vec::new();
    for (name, end) in target {
        let def = &action["parameters"][name];
        let Some(axis) = def["axis_id"].as_str() else {
            return Ok(paths);
        };
        let Some(&measured) = feedback.positions.get(axis) else {
            return Ok(paths);
        };
        let Some(lo) = def["minimum"].as_f64() else {
            return Ok(paths);
        };
        let Some(hi) = def["maximum"].as_f64() else {
            return Ok(paths);
        };
        if hi <= lo || !(hi - lo).is_finite() {
            return Ok(paths);
        }
        let from = measured.clamp(lo, hi);
        start.insert(name.clone(), from);
        ranges.push(((from - end).abs() / (hi - lo), name, lo, hi));
    }
    ranges.sort_by(|a, b| a.0.total_cmp(&b.0));
    // A turn can finish a previous detour after a fresh observation.
    for &(distance, name, _, _) in &ranges {
        if distance > 0.01 && paths.len() < MAX_ROUTES {
            let mut turn = target.clone();
            turn.insert(name.clone(), start[name]);
            if turn != start {
                paths.push(vec![turn, target.clone()]);
            }
        }
    }
    for (_, name, lo, hi) in ranges {
        for bound in [lo, hi] {
            if paths.len() >= MAX_ROUTES {
                return Ok(paths);
            }
            let edge = if bound == lo {
                start[name].min(target[name])
            } else {
                start[name].max(target[name])
            };
            let offset = edge + 0.6 * (bound - edge);
            if (edge - offset).abs() < 0.01 * (hi - lo) {
                continue;
            }
            let mut first = start.clone();
            let mut second = target.clone();
            first.insert(name.clone(), offset);
            second.insert(name.clone(), offset);
            if first != second {
                paths.push(vec![first, second, target.clone()]);
            }
        }
    }
    Ok(paths)
}

/// Search from one observed revision. The host supplies a fresh full integration
/// copy per candidate. Only a clean first leg can be proposed for dispatch.
pub fn plan<P: Physics>(
    execution: &Execution,
    config: &Value,
    request: &ObservationRequest,
    goal: &TrajectoryGoal,
    solved: Option<&Value>,
    geometry_bodies: &BTreeMap<String, String>,
    mut fresh: impl FnMut() -> Result<P, Error>,
) -> Result<Value, Error> {
    let target = trajectory::resolve_parameters(execution, config, request, goal, solved)?;
    let paths = routes(execution, goal, &target)?;
    let mut candidates = Vec::new();
    let mut best: Option<(bool, usize, usize)> = None;
    let mut total = 0;
    let mut incomplete = false;
    for path in paths {
        if total >= MAX_STEPS {
            incomplete = true;
            break;
        }
        let mut physics = fresh()?;
        let mut fork = execution.fork_preview()?;
        let mut legs = Vec::new();
        let mut review = false;
        let mut rejected = None;
        let before = total;
        for parameters in path {
            if total >= MAX_STEPS {
                incomplete = true;
                rejected = Some("preview_budget_exhausted".to_owned());
                break;
            }
            let revision = fork.interactive_capabilities()?["runtime_revision"]
                .as_u64()
                .ok_or_else(|| fail("Missing candidate revision"))?;
            let leg = TrajectoryGoal {
                expected_revision: revision,
                parameters,
                position_scene_m: None,
                tool_z_scene: None,
                ..goal.clone()
            };
            let Ok(params) = trajectory::resolve_parameters(&fork, config, request, &leg, None)
            else {
                rejected = Some("invalid_waypoint".to_owned());
                break;
            };
            let (sample, next) = trajectory::simulate(
                &fork,
                request,
                &leg,
                params,
                &mut physics,
                geometry_bodies,
                trajectory::MAX_STEPS.min(MAX_STEPS - total),
            )?;
            fork = next;
            total += sample["physics_steps"].as_u64().unwrap() as usize;
            let status = sample["status"].as_str().unwrap_or("unknown");
            legs.push(json!({
                "parameters":leg.parameters,"status":status,"physics_steps":sample["physics_steps"],
                "contacts":sample["contact_changes"],"withheld_pair_count":sample["withheld_pair_count"],
                "fault_code":sample["fault_diagnostic"]["code"],"predicted_grasp_loss":sample["predicted_grasp_loss"]
            }));
            match status {
                "completed_without_observed_contact_changes" => {}
                "completed_with_contact_changes" => review = true,
                _ => {
                    incomplete |= status == "preview_budget_exhausted";
                    rejected = Some(status.to_owned());
                    break;
                }
            }
        }
        let steps = total - before;
        if rejected.is_none() {
            let score = (review, steps, candidates.len());
            best = Some(best.map_or(score, |previous| previous.min(score)));
        }
        let result = rejected.as_deref().unwrap_or(if review {
            "contact_review_required"
        } else {
            "candidate"
        });
        candidates.push(json!({"status":result,"physics_steps":steps,"legs":legs}));
        if best.is_some_and(|(review, _, i)| !review && i == 0) {
            break;
        }
    }
    let selected = best.map(|(_, _, i)| i);
    let (status, next) = match best {
        Some((false, _, i)) => (
            "plan_found",
            json!({"action_id":goal.action_id,"epoch":goal.epoch,
                "expected_revision":goal.expected_revision,
                "parameters":candidates[i]["legs"][0]["parameters"]}),
        ),
        Some((true, _, _)) => ("contact_review_required", Value::Null),
        None if incomplete => ("planning_budget_exhausted", Value::Null),
        None => ("no_plan_found", Value::Null),
    };
    Ok(json!({
        "status":status,"preview_only":true,"executed":false,"path_verified":false,
        "epoch":goal.epoch,"runtime_revision":goal.expected_revision,"action_id":goal.action_id,
        "resolved_parameters":target,"physics_steps":total,"maximum_physics_steps":MAX_STEPS,
        "maximum_candidates":MAX_ROUTES,"budget_exhausted":incomplete,
        "candidates":candidates,"selected_index":selected,"next_action":next,
        "limitations":["sampled joint-space search","observe and replan after each action",
            "no continuous clearance or hardware safety guarantee"]
    }))
}
