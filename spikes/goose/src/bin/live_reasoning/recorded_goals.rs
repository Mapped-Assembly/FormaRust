// Credential-free regressions from recorded agent tool inputs. No reference waypoints.
use super::*;
use std::path::Path;

fn measure_context(root: &Path) {
    let input = std::fs::read(root.join("queries.json")).unwrap();
    let sessions: Vec<Vec<Value>> = serde_json::from_slice(&input).unwrap();
    assert_eq!(sessions.len(), 24);
    let (mut old_bytes, mut compact_bytes, mut bounded_bytes) = (0, 0, 0);
    let (mut attempts, mut admitted) = (0, 0);
    let (mut observations, mut deltas, mut snapshots_bytes, mut projected_bytes) = (0, 0, 0, 0);
    for entries in sessions {
        let mut previous = None;
        let mut sequence = 0;
        let mut reconstructed = Value::Null;
        let mut history = Vec::new();
        for entry in entries {
            let tool = entry["tool"].as_str().unwrap();
            let result = &entry["result"];
            old_bytes += result.to_string().len();
            let view = working_view::model_view(tool, result.clone());
            compact_bytes += view.to_string().len();
            if tool == "observe" {
                sequence += 1;
                observations += 1;
                let packet = perception::project(previous.as_ref(), result, sequence, false);
                if packet["perception"]["kind"] == "delta" {
                    deltas += 1;
                    assert_eq!(packet["perception"]["base_sequence"], sequence - 1);
                }
                snapshots_bytes += view.to_string().len();
                projected_bytes += packet.to_string().len();
                reconstructed = perception::reconstruct(reconstructed, packet);
                assert_eq!(reconstructed, view);
                previous = Some(result.clone());
            }
            if tool == "check_grasp_feasibility" {
                attempts += 1;
                if let Some(reason) = working_view::decline(&history, &entry["command"]) {
                    let declined = working_view::declined_result(reason, &entry["command"]);
                    bounded_bytes += declined.to_string().len();
                    continue;
                }
                admitted += 1;
                history.push(entry);
            }
            bounded_bytes += view.to_string().len();
        }
    }
    assert_eq!(attempts, 461);
    assert!(admitted < attempts);
    assert!(compact_bytes < old_bytes);
    assert!(bounded_bytes < compact_bytes);
    assert!(deltas > 0 && projected_bytes < snapshots_bytes);
    let metrics = json!({"observations":observations,"deltas":deltas,
        "p57_observation_bytes":snapshots_bytes,"p6_observation_bytes":projected_bytes,
        "grasp_queries":attempts,"admitted_queries":admitted,
        "result_bytes_compact_with_limits":bounded_bytes,
        "result_bytes_before":old_bytes,"result_bytes_compact":compact_bytes});
    println!("P5.7 offline tool comparison {metrics}");
    std::fs::write(root.join("context.json"), metrics.to_string()).unwrap();
}

#[tokio::test]
#[ignore = "requires prepared P5.6 archive and native service"]
async fn recorded_goals_through_goose() {
    let directory = std::env::var("FORMA_P57_ROOT").unwrap();
    let root = Path::new(&directory);
    let binary = std::env::var("FORMA_TEST_BINARY").unwrap();
    measure_context(root);
    let cases: Vec<Value> =
        serde_json::from_slice(&std::fs::read(root.join("cases.json")).unwrap()).unwrap();
    assert_eq!(cases.len(), 27);
    for case in cases {
        let id = case["id"].as_str().unwrap();
        let fixture = case["fixture"].as_str().unwrap();
        let mut session = session();
        let mut native = Physical::start(
            &binary,
            &format!("{fixture}/machine-package.json"),
            &format!("{fixture}/observation.json"),
        )
        .unwrap();
        let initial = native.call(json!({"op":"observe"})).unwrap();
        {
            let mut trace = session.trace.lock().unwrap();
            if case["revision"] == 0 {
                initialize_scene(&mut native, &initial, &mut trace).unwrap();
            } else {
                // Recreate the sole mid-session query at its original revision.
                for cmd in case["prefix"].as_array().unwrap() {
                    let result = native.call(cmd.clone()).unwrap();
                    assert_eq!(result["receipt"]["status"], "completed");
                    let action = json!({"tool":"move_end_effector","command":cmd,"result":result});
                    trace.timeline.push(action.clone());
                    trace.physical_calls.push(action);
                    trace.mutation_attempts += 1;
                }
            }
        }
        session.physical = Some(Arc::new(Mutex::new(native)));
        let first = Observe::invoke(&session, ObservationRequest::default()).await.unwrap();
        let snapshot: Value = serde_json::from_str(&first.observation_json).unwrap();
        assert_eq!(snapshot["perception"]["kind"], "snapshot");
        let revision = session.trace.lock().unwrap().last_revision.unwrap();
        if case["revision"] != 0 {
            assert_eq!(case["revision"], revision);
        }
        let input = serde_json::from_value(case["input"].clone()).unwrap();
        let response = PlanAndExecuteStep::invoke(&session, input).await.unwrap();
        let reply: Value = serde_json::from_str(&response.result_json).unwrap();
        let moved = reply["receipt"]["status"] == "completed";
        {
            let trace = session.trace.lock().unwrap();
            let last = trace.timeline.last().unwrap();
            if moved {
                assert_eq!(last["tool"], "execute_planned_step");
                assert_eq!(last["command"]["action"]["expected_revision"], revision);
                assert!(trace.last_revision.is_none());
            } else {
                assert_eq!(last["tool"], "plan_trajectory");
                assert!(reply["next_action"].is_null());
                assert_eq!(trace.last_revision, Some(revision));
            }
        }
        let next = Observe::invoke(&session, ObservationRequest::default()).await.unwrap();
        let packet: Value = serde_json::from_str(&next.observation_json).unwrap();
        let trace = session.trace.lock().unwrap();
        assert_eq!(packet["perception"]["kind"], "delta");
        let base = perception::reconstruct(Value::Null, snapshot);
        assert_eq!(
            perception::reconstruct(base, packet),
            working_view::model_view("observe", trace.last_observation.clone().unwrap())
        );
        assert_eq!(trace.last_revision.unwrap() > revision, moved);
        assert_eq!(trace.inference_requests, 0);
        assert!(!trace.terminal);
        let record = json!({"initial":initial,"trace":&*trace,"final_state":trace.last_observation});
        std::fs::write(root.join(format!("traces/{id}.json")), record.to_string()).unwrap();
        println!("P5.7 {id} status {} moved {moved}", reply["status"]);
    }
}
