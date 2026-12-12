//! Bounded, read-only search over authorized package motions.
use crate::{
    execution::{Execution, Physics},
    observation::ObservationRequest,
    trajectory::{self, TrajectoryGoal},
    Error,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

type Targets = BTreeMap<String, f64>;
const MAX_ROUTES: usize = 7;
const MAX_STEPS: usize = 30_000;

fn fail(message: &str) -> Error {
    Error::new("TRAJECTORY_PLANNING", "plan", message)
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
