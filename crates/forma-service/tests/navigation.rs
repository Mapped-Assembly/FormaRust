#![cfg(feature = "mujoco")]
//! Exercise the public CLI with a pinned native model and no authored paths.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, process::Command};

fn preview(y: f64, goal: [f64; 2]) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let xml = format!(
        r#"<mujoco><worldbody>
        <geom type="plane" size="0 0 0.1"/>
        <body name="cart" pos="-1 0 0.1"><freejoint name="mobile"/>
          <geom type="box" size="0.1 0.1 0.1"/>
          <body pos="0.1 0 0.1"><geom type="box" size="0.1 0.1 0.1"/></body>
        </body>
        <body pos="0 {y} 0.2" euler="0 0 90"><geom type="box" size="0.5 0.04 0.2"/></body>
        <geom type="box" pos="0 0 2" size="2 2 0.05"/>
    </worldbody></mujoco>"#
    );
    let config = json!({"model":"model.xml","definition":{"axes":[]},
        "artifacts":[{"path":"model.xml","sha256":format!("{:x}",Sha256::digest(xml.as_bytes()))}]});
    let query = json!({"body":"cart","search":{"bounds":{"min":[-2,-2],"max":[2,2]},
        "goal":goal,"clearance":0.05,"resolution":0.1,"max_expansions":5000}});
    for (file, data) in [
        ("model.xml", xml),
        ("configuration.json", config.to_string()),
        ("query.json", query.to_string()),
    ] {
        fs::write(dir.path().join(file), data).unwrap();
    }
    let output = Command::new(env!("CARGO_BIN_EXE_forma-service"))
        .current_dir(dir.path())
        .args(["navigate", "configuration.json", "query.json"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn navigation_changes_with_geometry() {
    let goal = [1.03, 0.];
    let v = preview(0., goal);
    assert_eq!(v, preview(0., goal));
    assert_eq!(v["joints"]["names"], json!(["mobile"]));
    assert_eq!(v["snapshot"]["obstacles"].as_array().unwrap().len(), 1);
    assert!((v["snapshot"]["radius"].as_f64().unwrap() - 0.2_f64.hypot(0.1)).abs() < 1e-10);
    let points = v["plan"]["waypoints"].as_array().unwrap();
    assert_eq!(points.first().unwrap(), &json!([-1.0, 0.0]));
    assert_eq!(points.last().unwrap(), &json!(goal));
    assert!(points.iter().any(|p| p[1].as_f64().unwrap().abs() > 0.77));
    assert_eq!(
        preview(1.2, goal)["plan"]["waypoints"],
        json!([[-1.0, 0.0], goal])
    );
    assert_eq!(preview(0., [0., 0.])["plan"]["status"], "blocked_goal");
}
