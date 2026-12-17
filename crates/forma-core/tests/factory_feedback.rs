//! Admission tests for the factory boundary. Physical success is exercised with MuJoCo.
use forma_core::{
    execution::{Execution, Feedback},
    factory,
};
use serde_json::{json, Value};

fn fixture() -> (Value, Value, Value) {
    (
        serde_json::from_str(include_str!(
            "../../../fixtures/feedback-transfer/machine-package.json"
        ))
        .unwrap(),
        serde_json::from_str(include_str!(
            "../../../fixtures/feedback-transfer/task.json"
        ))
        .unwrap(),
        serde_json::from_str(include_str!(
            "../../../fixtures/feedback-transfer/configuration.json"
        ))
        .unwrap(),
    )
}
fn open(pkg: &Value, task: &Value, cfg: &Value) -> Result<Execution, forma_core::Error> {
    let initial = Feedback {
        time_s: 0.,
        positions: [("slide".into(), 0.)].into(),
        observations: pkg["actions"][0]["completion"]["conditions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| (c["observation"].as_str().unwrap().to_owned(), 0.))
            .collect(),
        fault: None,
        joints: vec![],
    };
    Execution::new(pkg, task, cfg, 0.002, initial)
}
#[test]
fn clock_and_injected_receipts_cannot_authorize_motion() {
    let (_, task, _) = fixture();
    let mut r = json!({"project":task["factory"]["project"],"until":u32::MAX});
    let run =
        |v: &Value| serde_json::from_str::<Value>(&factory::run_json(&v.to_string())).unwrap();
    assert_eq!(run(&r)["error"]["code"], "JOB");
    r["project"]["jobs"][0]["duration"] = json!(1);
    assert_eq!(run(&r)["error"]["code"], "VIRTUAL_ONLY");
    r["receipts"] = json!([{"status":"completed"}]);
    assert_eq!(run(&r)["error"]["code"], "SCHEMA");
}
#[test]
fn missing_or_wrong_binding_fails_closed() {
    let (mut pkg, task, cfg) = fixture();
    for (key, value) in [
        ("resource", json!("packing")),
        ("duration", json!(1)),
        ("arrival", json!(10)),
    ] {
        let mut t = task.clone();
        t["factory"]["project"]["jobs"][0][key] = value;
        assert!(open(&pkg, &t, &cfg).is_err());
    }
    let mut t = task.clone();
    t["factory"]["project"]["jobs"][0]["action"]["id"] = json!("blank");
    assert!(open(&pkg, &t, &cfg).is_err());
    pkg["actions"][0]["completion"]["conditions"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    assert!(open(&pkg, &task, &cfg).is_err());
}
#[test]
fn cancellation_keeps_load_reserved_until_reconciled() {
    let (pkg, task, cfg) = fixture();
    let mut run = open(&pkg, &task, &cfg).unwrap();
    run.start().unwrap();
    run.cancel();
    let state = &run.snapshot()["factory"];
    assert_eq!(state["status"], "reconciliation_required");
    assert_eq!(
        state["running"]["transfer"]["locks"],
        json!(["entity/carton"])
    );
    assert_eq!(state["ledger"]["active"]["carton"]["at"], "infeed");
    assert_eq!(state["pending"], json!(["dispatch"]));
    assert!(state["gate"]["receipt_index"].is_null());
    assert!(run.start().is_err());
}
