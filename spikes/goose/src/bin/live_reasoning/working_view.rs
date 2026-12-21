//! Compact model-facing copies. Replay and evaluation always use the original values.
use serde_json::{json, Value};

const GEOMETRIC_LIMIT: usize = 6;
const DYNAMIC_LIMIT: usize = 2;

/// Bound independent searches from a single measured state. Re-observing the
/// same state never resets a limit. Failed native queries count too.
pub(super) fn decline(timeline: &[Value], command: &Value) -> Option<&'static str> {
    let goal = &command["goal"];
    let mut used = 0;
    for entry in timeline {
        let previous = &entry["command"];
        if previous["op"] != "check_grasp_feasibility" {
            continue;
        }
        let other = &previous["goal"];
        if other["epoch"] == goal["epoch"]
            && other["expected_revision"] == goal["expected_revision"]
            && other["dynamic"] == goal["dynamic"]
        {
            if previous == command {
                return Some("duplicate_grasp_preview");
            }
            used += 1;
        }
    }
    let limit = if goal["dynamic"] == true {
        DYNAMIC_LIMIT
    } else {
        GEOMETRIC_LIMIT
    };
    (used >= limit).then_some("grasp_preview_limit")
}

/// A declined request has no simulated outcome and confers no execution authority.
pub(super) fn declined_result(reason: &str, command: &Value) -> Value {
    json!({"status":reason,"executed":false,"preview_performed":false,
        "runtime_revision":command["goal"]["expected_revision"],
        "guidance":"Use existing evidence to choose a justified step, or stop if uncertain."})
}

fn remove(value: &mut Value, keys: &[&str]) {
    if let Some(object) = value.as_object_mut() {
        for key in keys {
            object.remove(*key);
        }
    }
}

/// Keep feedback, scope, force/hold state and limits. Leave static detail
/// available through get_capabilities and inspect_object.
pub(super) fn model_view(tool: &str, mut result: Value) -> Value {
    remove(&mut result, &["recorded_observations"]);
    if tool == "observe" {
        if let Some(actions) = result["capabilities"]["actions"].as_array() {
            let ids: Vec<_> = actions.iter().map(|a| &a["action_id"]).collect();
            let summary = json!({"action_ids":ids,
                "cartesian_action":result["capabilities"]["cartesian"]["action_id"],
                "details":"get_capabilities"});
            result["capabilities"] = summary;
        }
        let o = &mut result["observation"];
        if let Some(objects) = o["objects"].as_object_mut() {
            for body in objects.values_mut() {
                remove(
                    body,
                    &["source_digest", "cloud_version_id", "asset_version"],
                );
            }
        }
        if let Some(forces) = o["normal_force_n"].as_object_mut() {
            forces.retain(|_, f| f.as_f64() != Some(0.0));
            o["zero_normal_forces_omitted"] = json!(true);
        }
    } else if tool == "check_grasp_feasibility" {
        // IK targets are not motion authority. Retain residuals, interference,
        // bilateral evidence, unknowns, force measurements and stage faults.
        if let Some(ik) = result.get_mut("ik") {
            remove(ik, &["targets"]);
        }
        remove(&mut result, &["maximum_samples", "sampling"]);
        if result["dynamic"].is_object() {
            remove(
                &mut result["dynamic"],
                &["integration_state_copy", "batches"],
            );
        }
    } else if tool == "plan_trajectory" {
        // The chosen route retains its measurements, including withheld counts.
        let selected = result["selected_index"].as_u64();
        if let Some(routes) = result["candidates"].as_array_mut() {
            for (i, route) in routes.iter_mut().enumerate() {
                if Some(i as u64) != selected {
                    remove(route, &["legs"]);
                }
            }
        }
    } else if result["observation"].is_object() {
        // An action receipt never substitutes for an explicit observation.
        remove(&mut result, &["observation"]);
        result["observe_required"] = json!(true);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_limits_survive_repeat_observation_but_allow_new_state_and_dynamics() {
        let mut history = Vec::new();
        let mut command = json!({"op":"check_grasp_feasibility","goal":{
            "epoch":"a","expected_revision":0,"dynamic":false}});
        for i in 0..GEOMETRIC_LIMIT {
            command["goal"]["object_id"] = json!(i);
            assert_eq!(decline(&history, &command), None);
            history.push(json!({"command":command}));
            assert_eq!(decline(&history, &command), Some("duplicate_grasp_preview"));
        }
        history.push(json!({"tool":"observe"}));
        command["goal"]["object_id"] = json!(99);
        assert_eq!(decline(&history, &command), Some("grasp_preview_limit"));
        command["goal"]["dynamic"] = json!(true);
        assert_eq!(decline(&history, &command), None);
        command["goal"]["dynamic"] = json!(false);
        command["goal"]["expected_revision"] = json!(1);
        assert_eq!(decline(&history, &command), None);
    }

    #[test]
    fn projection_preserves_unknowns_holds_and_contact_evidence() {
        let state = json!({"observation":{"grasp_hold":{"loss_latched":true},
            "normal_force_n":{"absent":null,"zero":0.0,"jaw":3.0}}});
        let compact = model_view("observe", state.clone());
        let o = &compact["observation"];
        assert_eq!(o["grasp_hold"]["loss_latched"], true);
        assert_eq!(o["normal_force_n"], json!({"absent":null,"jaw":3.0}));
        assert_eq!(state["observation"]["normal_force_n"]["zero"], 0.0);
        let plan = json!({"selected_index":1,"candidates":[{"legs":[]},
            {"legs":[{"predicted_grasp_loss":true,"withheld_pair_count":1}]}]});
        let compact = model_view("plan_trajectory", plan.clone());
        assert_eq!(compact["candidates"][1], plan["candidates"][1]);
    }
}
