//! Verify the published control and the native command's fail-closed exit status.
use serde_json::{json, Value};
use std::process::{Command, Stdio};

fn run(trial: &Value) -> (bool, Value) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_forma-service"))
        .arg("verify-sweep")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(child.stdin.take().unwrap(), trial).unwrap();
    let out = child.wait_with_output().unwrap();
    let report = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&out.stderr)));
    (out.status.success(), report)
}

#[test]
fn continuous_control_exits_successfully_only_for_full_clearance() {
    let mut trial: Value = serde_json::from_str(include_str!(
        "../../../fixtures/non-penetration/rotating-plate.json"
    ))
    .unwrap();
    let (ok, blocked) = run(&trial);
    assert!(!ok);
    assert_eq!(blocked["decision"], "blocked");
    let [lo, hi]: [f64; 2] = serde_json::from_value(blocked["bracket"].clone()).unwrap();
    let limit = 0.2203326066435;
    assert!(lo <= limit && limit <= hi && hi - lo <= 1e-5);
    assert_eq!(blocked["safe_fraction"], lo);
    trial["request"]["max_queries"] = json!(0);
    let (ok, unknown) = run(&trial);
    assert!(!ok);
    assert_eq!(unknown["decision"], "unresolved");
    assert_eq!(unknown["safe_fraction"], 0.);
    trial["request"]
        .as_object_mut()
        .unwrap()
        .remove("max_queries");
    trial["scene"]["instances"][1]["transform"]["translation_m"][0] = json!(0.015);
    let (ok, clear) = run(&trial);
    assert!(ok);
    assert_eq!(clear["decision"], "verified");
    assert_eq!(clear["path_verified"], true);
    assert_eq!(clear["safe_fraction"], 1.);
}
