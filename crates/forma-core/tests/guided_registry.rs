//! Registry parity, dependency closure and isolated component journals.
use forma_core::guided::{registry::Registry, Outcome, Run};
use serde_json::{json, Value};

fn scope() -> Value {
    json!({"physical_structure":true,"mechanical_motion":false,"wiring":false,"electrical_control":false,
           "fluid_network":false,"biological_experiment":false})
}

#[test]
fn pinned_registry_and_decision_guards() {
    let reg = Registry::native();
    assert_eq!(
        reg.digest(),
        "bafcd4a98919d37084f88912bf681941df4aafe89ed8d4764a43c2bdb2d2de47"
    );
    let project = json!({"product_id":"sample","brief":"A plate."});
    let request = reg.prepare(&project).unwrap();
    assert_eq!(
        request["request_sha256"],
        "e2bc59107a4d7ae9de31b8172bb0baf700f2fda54b7f8b8a1eade022c38af837"
    );
    let mut d = json!({"scope":scope(),"request_sha256":request["request_sha256"],"reasons":{"mechanical":"plate"}});
    assert_eq!(
        reg.apply(&project, &d).unwrap()["tasks"][0]["status"],
        "blocked"
    );
    let mut changed = project.clone();
    changed["brief"] = json!("Changed");
    assert!(reg.apply(&changed, &d).is_err());
    d["scope"]["wiring"] = json!(1);
    assert!(reg.apply(&project, &d).is_err());
    d["scope"] = scope();
    d["reasons"]["electrical"] = json!("Unrequested");
    assert!(reg.apply(&project, &d).is_err());
    d["scope"]["domains"] = json!(["electrical"]);
    assert!(reg.apply(&project, &d).is_err());
    d["registry_sha256"] = json!(reg.digest());
    assert_eq!(
        reg.apply(&project, &d).unwrap()["tasks"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    d["scope"]["domains"] = json!(["oops"]);
    assert!(reg.apply(&project, &d).is_err());
    d["scope"]["domains"] = json!(["electrical"]);
    d["registry_sha256"] = json!("0".repeat(64));
    assert!(reg.apply(&project, &d).is_err());
}

#[test]
fn registry_dependency_closure_and_missing_owner() {
    let mut entries: Value =
        serde_json::from_str(include_str!("../src/guided/domains.json")).unwrap();
    entries[0]["dependencies"] = json!([{"domain":"electrical","relationship":"drive","required":true},
        {"domain":"thermal","relationship":"heat","required":false}]);
    entries[1]["dependencies"] = json!([{"domain":"space","relationship":"host","required":true},
        {"domain":"mechanical","relationship":"body","required":true}]);
    let reg = Registry::from_json(&entries.to_string()).unwrap();
    let p = json!({"product_id":"id","brief":"assembly"});
    let d = json!({"scope":scope(),"request_sha256":reg.prepare(&p).unwrap()["request_sha256"],
        "reasons":{"mechanical":"frame","electrical":"drive","space":"host"}});
    let plan = reg.apply(&p, &d).unwrap();
    let tasks = plan["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 3);
    assert_eq!(tasks[1]["domain"], "electrical");
    assert_eq!(tasks[2]["domain"], "space");
    assert!(tasks[1]["unresolved_dependencies"][0]
        .as_str()
        .unwrap()
        .contains("space"));
    assert_eq!(tasks[2]["status"], "blocked");
    entries[1] = entries[0].clone();
    assert!(Registry::from_json(&entries.to_string()).is_err());
}

fn answer(run: &mut Run, value: Value) {
    let key = run.begin("test").unwrap();
    run.finish(&key, Outcome::Answer(value)).unwrap();
}

#[test]
fn independent_tasks_preserve_progress_and_do_not_merge_incomplete_parts() {
    let brief="Component second on first: wood. Width: 4 mm. Height: 8 mm. Thickness: 5 mm.\nComponent first: glass. Width: 30 mm. Height: 40 mm. Thickness: 7 mm.";
    let mut run = Run::new("kit", brief, 2).unwrap();
    answer(
        &mut run,
        json!({"scope":scope(),"reasons":{"mechanical":"two parts"}}),
    );
    answer(
        &mut run,
        json!({"context":{"scope":"assembly","geometric_requirements":["parts"],"loads":["unknown"],"manufacturing_constraints":["unknown"]}}),
    );
    let good = json!({"material":"wood","dimensions_mm":{"width":4,"height":8,"thickness":5}});
    assert_eq!(run.turn()["next_action"]["task_id"], "component/second");
    answer(&mut run, good.clone());
    let before = run.turn();
    assert_eq!(before["next_action"]["task_id"], "component/first");
    answer(&mut run, good.clone());
    let mut restored = Run::restore(&run.turn()).unwrap();
    assert_eq!(restored.turn()["remaining_attempts"], 1);
    answer(&mut restored, good);
    let exhausted = Run::restore(&restored.turn()).unwrap().turn();
    assert_eq!(exhausted["status"], "exhausted");
    assert_eq!(exhausted["tasks"], before["tasks"]);
    assert_eq!(exhausted["accepted"], before["accepted"]);
    assert_eq!(
        exhausted["next_action"]["action_id"],
        before["next_action"]["action_id"]
    );
    assert!(exhausted["result"].is_null());
    assert!(Run::new("kit", "Component a on b: steel\nComponent b on a: steel", 2).is_err());
    assert!(Run::new("kit", "Component a on absent: steel", 2).is_err());
}

#[test]
fn explicit_domains_survive_missing_providers_without_a_mechanical_fallback() {
    let mut run = Run::new("room", "Thermal context and room", 2).unwrap();
    let mut s = scope();
    s["physical_structure"] = json!(false);
    s["domains"] = json!(["thermal", "space"]);
    answer(
        &mut run,
        json!({"scope":s,"reasons":{"thermal":"heat","space":"room"}}),
    );
    let t = run.turn();
    assert_eq!(t["next_action"]["task_id"], "context/thermal");
    assert_eq!(t["plan"]["tasks"][1]["domain"], "space");
    assert_eq!(t["blocked"].as_array().unwrap().len(), 2);
    answer(
        &mut run,
        json!({"context":{"scope":"room","thermal_requirements":["temperature"],"boundary_requirements":["unknown"],"evidence_requirements":["unknown"]}}),
    );
    assert!(run.completed());
    assert!(run.turn()["result"]["artifact"].is_null());
}
