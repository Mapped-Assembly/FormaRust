//! Prove that motion of the motor alone cannot satisfy loaded inspection.
#![cfg(feature = "mujoco")]

use forma_core::guided::studio::{catalog_checkpoint, StudioJob};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, process::Command};

fn execute(diameter: f64, coupled: bool) -> Value {
    let input = catalog_checkpoint(
        "contact_test",
        "mounting flange",
        "steel",
        [diameter, diameter, 13. * diameter / 132.],
        64. * diameter / 132.,
    )
    .unwrap();
    let mut job = StudioJob::restore(&input).unwrap();
    let mut output = job.next("catalog").unwrap();
    let files = &mut output["files"];
    if !coupled {
        // Change only the pin collision filter, then repin every dependent
        // digest so failure must come from physics, not artifact validation.
        let xml = files["model.xml"].as_str().unwrap().replace(
            r#"name="load_pin""#,
            r#"name="load_pin" contype="0" conaffinity="0""#,
        );
        let mut cfg: Value =
            serde_json::from_str(files["configuration.json"].as_str().unwrap()).unwrap();
        let model = cfg["artifacts"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|a| a["path"] == "model.xml")
            .unwrap();
        model["sha256"] = json!(format!("{:x}", Sha256::digest(xml.as_bytes())));
        files["model.xml"] = json!(xml);
        let digest = format!("{:x}", Sha256::digest(serde_json::to_vec(&cfg).unwrap()));
        files["configuration.json"] = json!(cfg.to_string());
        for name in ["machine-package.json", "task.json"] {
            let mut doc: Value = serde_json::from_str(files[name].as_str().unwrap()).unwrap();
            let pin = if name == "task.json" {
                &mut doc
            } else {
                &mut doc["adapter"]
            };
            pin["configuration_sha256"] = json!(digest);
            files[name] = json!(doc.to_string());
        }
    }
    let dir = tempfile::tempdir().unwrap();
    for name in [
        "configuration.json",
        "assembly.step",
        "cad.json",
        "model.xml",
        "task.json",
        "machine-package.json",
    ] {
        fs::write(dir.path().join(name), files[name].as_str().unwrap()).unwrap();
    }
    let run = Command::new(env!("CARGO_BIN_EXE_forma-service"))
        .arg("execute")
        .arg(dir.path().join("machine-package.json"))
        .arg(dir.path().join("task.json"))
        .output()
        .unwrap();
    serde_json::from_slice(&run.stdout)
        .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&run.stderr)))
}

#[test]
fn contact_transmits_load_and_disconnect_fails_closed() {
    for diameter in [132., 198.] {
        let run = execute(diameter, true);
        assert_eq!(run["status"], "completed", "{}", run["error"]);
        let receipts = run["receipts"].as_array().unwrap();
        assert_eq!(receipts.len(), 4);
        for (i, stop) in [(0, "stop_pos"), (2, "stop_neg")] {
            let o = &receipts[i]["observations"];
            let key = format!(r#"contact:["load_pin","{stop}"]"#);
            let force = o[key].as_f64().unwrap();
            assert!(force > 0.01);
            println!("Ø{diameter} {stop} {force:.5} N");
        }
        let disconnected = execute(diameter, false);
        assert_eq!(disconnected["status"], "faulted");
        assert!(disconnected["error"].to_string().contains("timed out"));
        assert_eq!(disconnected["receipts"], json!([]));
        let feedback = &disconnected["feedback"];
        assert!((feedback["positions"]["yaw"].as_f64().unwrap() + 60.).abs() < 0.15);
        assert_eq!(feedback["observations"]["body:follower:rotation_3"], 0.);
    }
}
