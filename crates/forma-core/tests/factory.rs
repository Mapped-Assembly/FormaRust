use forma_core::factory::run_json;
use serde_json::{json, Value};
fn mill() -> Value {
    json!({"project":serde_json::from_str::<Value>(include_str!("../../../fixtures/factory/mill.json")).unwrap(),"until":26,"inputs":[]})
}
fn run(input: &Value) -> Value {
    serde_json::from_str(&run_json(&input.to_string())).unwrap()
}
#[test]
fn independent_jobs_and_conservation() {
    let mut r = mill();
    r["until"] = json!(3);
    let s = &run(&r)["snapshot"];
    assert_eq!(s["running"]["fold"]["until"], 8);
    assert_eq!(s["running"]["cut"]["until"], 8);
    r["until"] = json!(26);
    let s = &run(&r)["snapshot"];
    assert_eq!(s["status"], "complete");
    assert_eq!(s["ledger"]["active"], json!({"remainder":{"at":"mill"}}));
    assert_eq!(s["ledger"]["history"]["events"][1]["operation"], "cut");
    assert_eq!(s["ledger"]["history"]["events"][2]["operation"], "fold");
    r["project"]["jobs"].as_array_mut().unwrap().reverse();
    assert_eq!(&run(&r)["snapshot"], s);
}
#[test]
fn outage_recovery_and_retries() {
    let mut r = mill();
    let hold = json!({"id":"one","tick":1,"expected_revision":0,"change":{"op":"hold","resource":"Packing"}});
    r["inputs"] = json!([hold]);
    let s = run(&r);
    assert_eq!(s["snapshot"]["status"], "waiting");
    assert_eq!(
        s["snapshot"]["completed"],
        json!(["cut", "receipt", "recycle", "wrap"])
    );
    r["inputs"] = json!([hold, hold]);
    assert_eq!(s, run(&r));
    r["inputs"][1]["tick"] = json!(2);
    assert_eq!(run(&r)["error"]["code"], "CONFLICT");
    r["inputs"][1] = json!({"id":"two","tick":20,"expected_revision":0,"change":{"op":"resume","resource":"Packing"}});
    assert_eq!(run(&r)["error"]["code"], "REVISION");
    r["inputs"][1]["expected_revision"] = json!(1);
    r["until"] = json!(100);
    assert_eq!(run(&r)["snapshot"]["status"], "complete");
    r["inputs"][1]["tick"] = json!(0);
    assert_eq!(run(&r)["error"]["code"], "TIME");
}
#[test]
fn competing_jobs_and_cancel() {
    let mut r = mill();
    let mut alt = r["project"]["jobs"][1].clone();
    alt["resource"] = json!("Inbound");
    alt["id"] = json!("extra");
    r["project"]["jobs"].as_array_mut().unwrap().push(alt);
    r["until"] = json!(4);
    assert!(run(&r)["snapshot"]["running"]["extra"].is_null());
    r["inputs"] =
        json!([{"id":"stop","tick":4,"expected_revision":0,"change":{"op":"cancel","job":"cut"}}]);
    let s = run(&r);
    assert_eq!(s["snapshot"]["running"]["extra"]["until"], 12);
    assert_eq!(s["snapshot"]["ledger"]["active"]["yarn"]["at"], "mill");
    r["until"] = json!(20);
    assert_eq!(
        run(&r)["snapshot"]["ledger"]["history"]["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["action"]["process"] == "weave-and-trim")
            .count(),
        1
    );
}
#[test]
fn rejects_bad_balance_unknown_modes_and_cycles() {
    let mut r = mill();
    r["project"]["jobs"][1]["action"]["outputs"][0]["components"][0]["quantity"] = json!(1);
    assert_eq!(run(&r)["error"]["code"], "BALANCE");
    r = mill();
    r["project"]["jobs"][0]["after"] = json!(["ship"]);
    assert_eq!(run(&r)["error"]["code"], "DEPENDENCY");
    r = mill();
    r["project"]["jobs"][0]["feedback"] = json!("physics");
    assert_eq!(run(&r)["error"]["code"], "SCHEMA");
}
#[test]
fn limited_receiving_and_priority() {
    let p: Value =
        serde_json::from_str(include_str!("../../../fixtures/factory/warehouse.json")).unwrap();
    let mut r = json!({"project":p,"until":4});
    let s = run(&r);
    assert_eq!(s["snapshot"]["running"]["move-express"]["until"], 10);
    assert_eq!(s["snapshot"]["running"]["receive-west"]["until"], 8);
    r["project"]["resources"]["Forklift"] = json!(2);
    r["until"] = json!(21);
    assert_eq!(run(&r)["snapshot"]["next_tick"], 22);
    r["until"] = json!(22);
    assert_eq!(run(&r)["snapshot"]["status"], "complete");
}
