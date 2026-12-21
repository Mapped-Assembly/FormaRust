//! Exercise the browser adapter's success path on the native test host.
use forma_wasm::{audit_lifecycle, Lifecycle};
use serde_json::{json, Value};

#[test]
fn incremental_adapter_matches_batch_audit_after_restart() {
    let input = include_str!("../../../fixtures/lifecycle-mill.json");
    let mut fixture: Value = serde_json::from_str(input).unwrap();
    let events = fixture["history"]["events"].take();
    fixture["history"]["events"] = json!([]);
    let mut run = Lifecycle::new(&fixture["history"].to_string()).unwrap();
    for (index, event) in events.as_array().unwrap().iter().enumerate() {
        assert_eq!(run.apply(&event.to_string()).unwrap(), index as u64 + 1);
        if index == 4 {
            let snapshot: Value = serde_json::from_str(&run.snapshot().unwrap()).unwrap();
            run = Lifecycle::new(&snapshot["history"].to_string()).unwrap();
        }
    }
    run.verify(&fixture["observed"].to_string()).unwrap();
    assert_eq!(run.snapshot().unwrap(), audit_lifecycle(input).unwrap());
    let ids: Vec<String> = serde_json::from_str(&run.lineage("box").unwrap()).unwrap();
    assert!(ids.iter().any(|id| id == "yarn"));
}
