use forma_core::factory::schedule::run;
use serde_json::{json, Value};

fn plan() -> Value {
    let project: Value =
        serde_json::from_str(include_str!("../../../fixtures/factory/mill.json")).unwrap();
    json!({"open":{"project":project,"shifts":{"Loom":[[2,5],[13,18]]}}})
}

fn advance(id: u32, limit: u32) -> Value {
    json!({"advance":{"id":format!("step-{id}"),"expected_revision":id,"target":60,"max_ticks":limit}})
}

fn apply(saved: &mut String, request: Value) -> Value {
    let result = run(saved, &request.to_string());
    assert_eq!(result["ok"], true, "{result}");
    *saved = result["checkpoint"].as_str().unwrap().into();
    result["state"].clone()
}

#[test]
fn pause_keeps_locks_and_cadence_does_not_change_history() {
    let mut saved = String::new();
    let start = apply(&mut saved, plan());
    assert!(start["running"].get("cut").is_none());
    let mut uninterrupted = saved.clone();
    let mut expected = apply(&mut uninterrupted, advance(0, 4096));
    let mut observed = start;
    for tick in 1..=60 {
        observed = apply(&mut saved, advance(tick - 1, 1));
        assert_eq!(observed["tick"], tick);
        if (5..13).contains(&tick) {
            assert_eq!(observed["paused"], json!(["cut"]));
            assert_eq!(observed["running"]["cut"]["until"], 18);
            assert!(observed["running"]["cut"]["locks"]
                .as_array()
                .unwrap()
                .contains(&json!("entity/yarn")));
        }
        if tick == 8 {
            assert!(observed["completed"]
                .as_array()
                .unwrap()
                .contains(&json!("fold")));
        }
        if tick == 18 {
            assert!(observed["completed"]
                .as_array()
                .unwrap()
                .contains(&json!("cut")));
        }
    }
    for state in [&mut observed, &mut expected] {
        state.as_object_mut().unwrap().remove("revision");
    }
    assert_eq!(observed, expected);
    assert_eq!(expected["status"], "complete");
}

#[test]
fn invalid_windows_clock_and_physical_claims_never_publish() {
    for shifts in [
        json!({"Loom":[[1,4],[3,9]]}),
        json!({"Loom":[[2,2]]}),
        json!({"Loom":[]}),
        json!({"unknown":[[1,2]]}),
    ] {
        let mut p = plan();
        p["open"]["shifts"] = shifts;
        let result = run("", &p.to_string());
        assert_eq!(result["error"]["code"], "SHIFT");
        assert!(result.get("checkpoint").is_none());
    }
    let mut p = plan();
    let jobs = p["open"]["project"]["jobs"].as_array_mut().unwrap();
    let transfer = jobs
        .iter_mut()
        .find(|j| j["action"]["kind"] == "transfer")
        .unwrap();
    transfer["action"]["evidence"] = json!("sensor/fake");
    assert_eq!(run("", &p.to_string())["error"]["code"], "VIRTUAL_ONLY");
    let mut saved = String::new();
    apply(&mut saved, plan());
    for limit in [0, 4097] {
        let result = run(&saved, &advance(0, limit).to_string());
        assert_eq!(result["error"]["code"], "LIMIT");
        assert!(result.get("checkpoint").is_none());
    }
    let state = apply(&mut saved, advance(0, 5));
    let mut late = advance(1, 5);
    late["advance"]["inputs"] =
        json!([{"id":"late","tick":5,"expected_revision":0,"change":{"op":"cancel","job":"cut"}}]);
    assert_eq!(run(&saved, &late.to_string())["error"]["code"], "TIME");
    assert_eq!(run(&saved, "\"inspect\"")["state"], state);
}

#[test]
fn insufficient_horizon_does_not_take_capacity() {
    let mut p = plan();
    p["open"]["shifts"]["Loom"] = json!([[0, 7]]);
    let mut saved = String::new();
    apply(&mut saved, p);
    let state = apply(&mut saved, advance(0, 60));
    assert_eq!(state["status"], "waiting");
    assert!(state["running"].as_object().unwrap().is_empty());
    assert!(state["pending"].as_array().unwrap().contains(&json!("cut")));
}
