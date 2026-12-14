use super::*;

#[test]
fn exact_preview_rejects_stale_incomplete_and_unreviewed_evidence() {
    let mut trace = Trace::default();
    let action = json!({"epoch":"test","expected_revision":7,"action_id":"move","parameters":{}});
    let mut cmd = json!({"action":action,"position_scene_m":[0.1,0.2,0.3],"tool_z_scene":null});
    assert!(recovery::direct(&trace, &cmd, true).is_some());
    let mut goal = action;
    goal["position_scene_m"] = cmd["position_scene_m"].clone();
    goal["tool_z_scene"] = Value::Null;
    trace.timeline.push(
        json!({"provider_turn":0,"command":{"op":"check_trajectory_feasibility","goal":goal},
        "result":{"epoch":"test","runtime_revision":7,"status":"completed_with_contact_changes",
        "receipt_status":"completed","contact_telemetry_complete":true,"predicted_grasp_loss":false,
        "contact_evidence_truncated":false}}),
    );
    assert_eq!(
        recovery::direct(&trace, &cmd, false),
        Some("contact_review_required")
    );
    assert_eq!(
        recovery::direct(&trace, &cmd, true),
        Some("contact_review_required")
    );
    trace.inference_requests += 1;
    assert_eq!(recovery::direct(&trace, &cmd, true), None);
    for status in [
        "predicted_physical_fault",
        "predicted_grasp_loss",
        "preview_budget_exhausted",
        "indeterminate_contact_telemetry",
        "no_plan_found",
        "unknown",
    ] {
        trace.timeline[0]["result"]["status"] = json!(status);
        assert_eq!(
            recovery::direct(&trace, &cmd, true),
            Some("preview_rejected")
        );
    }
    trace.timeline[0]["result"]["status"] = json!("completed_without_observed_contact_changes");
    assert_eq!(recovery::direct(&trace, &cmd, false), None);
    cmd["tool_z_scene"] = json!([0, 1, 0]);
    assert!(recovery::direct(&trace, &cmd, true).is_some());
    cmd["tool_z_scene"] = Value::Null;
    cmd["action"]["expected_revision"] = json!(8);
    assert!(recovery::direct(&trace, &cmd, true).is_some());
}

#[test]
#[ignore = "requires extracted P8 conversations"]
fn archived_decisions_and_context() {
    let root = std::path::PathBuf::from(std::env::var("FORMA_P9").unwrap());
    let mut rows = Vec::new();
    let mut faults = 0;
    let mut roles = 0;
    let mut files: Vec<_> = std::fs::read_dir(&root)
        .unwrap()
        .map(|f| f.unwrap().path())
        .collect();
    files.sort();
    for path in files {
        let v: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let (mut original, mut selected, mut compacted) = (0, 0, 0);
        for role in v["roles"].as_array().unwrap() {
            roles += 1;
            let full: Conversation = serde_json::from_value(role.clone()).unwrap();
            let mut prefix = Conversation::empty();
            for msg in full.messages() {
                prefix.messages_mut().push(msg.clone());
                if !msg.is_tool_response() {
                    continue;
                }
                let bytes = serde_json::to_vec(&prefix).unwrap().len();
                original += bytes;
                if let Some(window) = recovery::window(&prefix) {
                    assert_eq!(
                        serde_json::to_value(&window.messages()[0]).unwrap(),
                        role[0]
                    );
                    let kept = serde_json::to_vec(&window).unwrap().len();
                    assert!(kept < bytes);
                    selected += kept;
                    compacted += 1;
                } else {
                    selected += bytes;
                }
            }
        }
        let mut trace = Trace::default();
        let mut declines = Vec::new();
        for (index, event) in v["events"].as_array().unwrap().iter().enumerate() {
            let cmd = &event["command"];
            let reason = match event["tool"].as_str().unwrap() {
                "observe" => {
                    trace.last_observation = Some(event["result"].clone());
                    None
                }
                "move_end_effector" => recovery::direct(&trace, cmd, true),
                "set_gripper" => recovery::closure(&trace, cmd),
                _ => None,
            };
            if let Some(reason) = reason {
                declines.push(json!({"index":index,"reason":reason}));
            }
            if event["result"]["status"] == "faulted" {
                assert!(reason.is_some());
                faults += 1;
            }
            if cmd["op"] == "set_gripper" {
                trace.physical_calls.push(event.clone());
            }
            // P8 predates explicit acknowledgements. Give each archived preview
            // the most permissive case of review on a separate turn.
            trace.inference_requests = index + 1;
            let mut prior = event.clone();
            prior["provider_turn"] = json!(index);
            trace.timeline.push(prior);
        }
        rows.push(
            json!({"case":path.file_stem().unwrap().to_str().unwrap(),"prefix_bytes":original,
            "window_bytes":selected,"compacted_prefixes":compacted,"declines":declines}),
        );
    }
    assert_eq!((rows.len(), roles, faults), (10, 14, 2));
    assert!(rows
        .iter()
        .any(|r| r["window_bytes"].as_u64() < r["prefix_bytes"].as_u64()));
    std::fs::write(
        root.join("report.json"),
        serde_json::to_string_pretty(&rows).unwrap(),
    )
    .unwrap();
}

#[tokio::test]
#[ignore = "requires pinned native gantry"]
async fn rejected_commands_preserve_state_and_permit_measured_regrasp() {
    let mut s = session();
    let path = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap())
        .join("../../fixtures/grasp-gantry");
    s.physical = Some(Arc::new(Mutex::new(
        Physical::start(
            &std::env::var("FORMA_TEST_BINARY").unwrap(),
            path.join("machine-package.json").to_str().unwrap(),
            path.join("observation.json").to_str().unwrap(),
        )
        .unwrap(),
    )));
    async fn read(s: &Session) -> Value {
        Observe::invoke(s, ObservationRequest::default())
            .await
            .unwrap();
        s.trace.lock().unwrap().last_observation.clone().unwrap()["observation"].clone()
    }
    async fn move_to(s: &Session, position: [f64; 3]) -> Value {
        CheckTrajectoryFeasibility::invoke(
            s,
            TrajectoryInput {
                action_id: "arm_joints".into(),
                position_scene_m: Some(position),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        s.trace.lock().unwrap().inference_requests += 1;
        let result = MoveEndEffector::invoke(
            s,
            DirectInput {
                position_scene_m: position,
                reviewed_contact_changes: true,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let result: Value = serde_json::from_str(&result.result_json).unwrap();
        assert_eq!(result["receipt"]["status"], "completed", "{result}");
        read(s).await
    }
    async fn jaws(s: &Session, close: bool) -> Value {
        let result = SetGripper::invoke(
            s,
            MotionInput {
                action_id: if close {
                    "close_gripper"
                } else {
                    "open_gripper"
                }
                .into(),
                parameters: if close {
                    BTreeMap::from([("position".into(), 0.)])
                } else {
                    BTreeMap::new()
                },
            },
        )
        .await
        .unwrap();
        serde_json::from_str(&result.result_json).unwrap()
    }
    let initial = read(&s).await;
    let cube = &initial["objects"]["cube"]["body_origin_scene_m"];
    let above = [cube[0].as_f64().unwrap(), 0.08, cube[2].as_f64().unwrap()];
    let declined = MoveEndEffector::invoke(
        &s,
        DirectInput {
            position_scene_m: above,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(declined.result_json.contains("exact_preview_required"));
    assert!(s.trace.lock().unwrap().last_revision.is_none());
    let refreshed = Prompt
        .prepare(&s, &s.conversation, InferenceInput::default())
        .await
        .unwrap();
    assert_eq!(refreshed.additional_messages.len(), 1);
    assert!(refreshed.additional_messages[0].as_concat_text().contains("host_observation"));
    assert_eq!(s.trace.lock().unwrap().last_observation.as_ref().unwrap()["observation"], initial);
    move_to(&s, above).await;
    move_to(&s, serde_json::from_value(cube.clone()).unwrap()).await;
    assert_eq!(jaws(&s, true).await["receipt"]["status"], "completed");
    let loaded = read(&s).await;
    assert_eq!(jaws(&s, true).await["status"], "release_before_regrasp");
    assert_eq!(read(&s).await, loaded);
    assert_eq!(jaws(&s, false).await["receipt"]["status"], "completed");
    read(&s).await;
    assert_eq!(jaws(&s, true).await["receipt"]["status"], "completed");
    read(&s).await;
    move_to(&s, above).await;
    Wait::invoke(&s, WaitInput { seconds: 0.6 }).await.unwrap();
    let state = read(&s).await;
    assert!(
        state["objects"]["cube"]["body_origin_scene_m"][1]
            .as_f64()
            .unwrap()
            > 0.05
    );
    assert!(state["gripper_contact_force_n"]["cube"]
        .as_array()
        .unwrap()
        .iter()
        .all(|n| n.as_f64().unwrap() > 0.01));
    assert!(!s.trace.lock().unwrap().terminal);
}
