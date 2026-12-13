//! Agent-side authorization and context selection. No simulation or task policy.
use super::*;

/// Start a shorter provider conversation only at a complete observation exchange.
/// Keep full history in Runtime for journaling, replay and role-local evidence.
pub(super) fn window(history: &Conversation) -> Option<Conversation> {
    let messages = history.messages();
    if messages.len() < 12 || !messages.last()?.is_tool_response() {
        return None;
    }
    for i in (4..messages.len() - 4).rev() {
        let response = &messages[i];
        let request = &messages[i - 1];
        if !response.is_tool_response()
            || !request.is_tool_call()
            || request.get_tool_request_ids() != response.get_tool_response_ids()
        {
            continue;
        }
        let snapshot = response.content.iter().any(|item| {
            item.as_tool_response_text()
                .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                .and_then(|outer| {
                    serde_json::from_str::<Value>(outer["observation_json"].as_str()?).ok()
                })
                .is_some_and(|v| {
                    v["perception"]["kind"] == "snapshot"
                        && v["observation"]["identity"].is_object()
                })
        });
        if snapshot {
            let retained =
                std::iter::once(messages[0].clone()).chain(messages[i - 1..].iter().cloned());
            return Conversation::new(retained).ok();
        }
    }
    None
}

/// Only an explicit native preview can authorize a direct Cartesian override.
/// Compare every IK input, including optional orientation and observed identity.
pub(super) fn direct(trace: &Trace, cmd: &Value, reviewed: bool) -> Option<&'static str> {
    let action = &cmd["action"];
    let goal = json!({"action_id":action["action_id"],"parameters":{},
        "epoch":action["epoch"],"expected_revision":action["expected_revision"],
        "position_scene_m":cmd["position_scene_m"],"tool_z_scene":cmd["tool_z_scene"]});
    let Some(event) = trace
        .timeline
        .iter()
        .rev()
        .take_while(|e| e["tool"] != "objective_boundary")
        .find(|e| {
            matches!(
                e["command"]["op"].as_str(),
                Some("check_trajectory_feasibility" | "plan_trajectory")
            )
        })
    else {
        return Some("exact_preview_required");
    };
    if event["command"]["op"] != "check_trajectory_feasibility" || event["command"]["goal"] != goal
    {
        return Some("exact_preview_required");
    }
    let r = &event["result"];
    if r["runtime_revision"] != goal["expected_revision"]
        || r["epoch"] != goal["epoch"]
        || r["contact_telemetry_complete"] != true
        || r["contact_evidence_truncated"] != false
        || r["predicted_grasp_loss"] != false
        || r["receipt_status"] != "completed"
        || !r["fault_diagnostic"].is_null()
        || !matches!(
            r["status"].as_str(),
            Some("completed_without_observed_contact_changes" | "completed_with_contact_changes")
        )
    {
        return Some("preview_rejected");
    }
    if r["status"] == "completed_with_contact_changes"
        && (!reviewed
            || event["provider_turn"]
                .as_u64()
                .is_none_or(|t| t >= trace.inference_requests as u64))
    {
        return Some("contact_review_required");
    }
    None
}

/// Never squeeze an already loaded gripper. After an attempted close, require
/// a completed non-grip gripper action and measured unloading before retry.
pub(super) fn closure(trace: &Trace, cmd: &Value) -> Option<&'static str> {
    let Some(observed) = trace.last_observation.as_ref() else {
        return Some("missing_observation");
    };
    let Some(actions) = observed["capabilities"]["actions"].as_array() else {
        return Some("missing_capabilities");
    };
    let is_close = |c: &Value| {
        actions
            .iter()
            .any(|a| a["action_id"] == c["action"]["action_id"] && a["handler"] == "grip")
    };
    if !is_close(cmd) {
        return None;
    }
    let previous = trace.physical_calls.iter().rev().find(|e| {
        e["command"]["op"] == "set_gripper"
            && (is_close(&e["command"]) || e["result"]["receipt"]["status"] == "completed")
    });
    if previous.is_some_and(|e| is_close(&e["command"])) {
        return Some("release_before_regrasp");
    }
    let forces = observed["observation"]["gripper_contact_force_n"].as_object();
    if forces.is_none_or(|map| {
        map.is_empty()
            || map.values().any(|sides| {
                sides.as_array().is_none_or(|pair| {
                    pair.len() != 2 || pair.iter().any(|v| v.as_f64().is_none_or(|n| n != 0.0))
                })
            })
    }) {
        return Some("verify_unloaded_gripper");
    }
    None
}

/// Keep rejected intent out of native replay. The observation was consumed,
/// so another attempt requires a fresh read and counts against the same budget.
pub(super) fn decline(trace: &mut Trace, command: Value, reason: &str) -> ToolResult {
    let guidance = if command["op"] == "set_gripper" {
        "Observe and inspect contacts. If supported, release, verify unloaded jaws, then reposition and reassess the grasp. Stop if unsafe."
    } else {
        "Observe and replan. For direct motion first check the exact trajectory and review contact changes. Do not repeat an unsafe move."
    };
    let result =
        json!({"status":reason,"executed":false,"observe_required":true,"guidance":guidance});
    trace
        .timeline
        .push(json!({"tool":command["op"],"declined_command":command,"result":result}));
    ToolResult {
        result_json: result.to_string(),
    }
}
