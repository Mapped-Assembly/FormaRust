//! Benchmarking must preserve the same evidence, even on a non-zero exit.
#![cfg(feature = "mujoco")]

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::Command};

#[test]
fn benchmark_is_independent_of_the_execution_verdict() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/feedback-transfer");
    let tmp = tempfile::tempdir().unwrap();
    let task = tmp.path().join("task.json");

    for (status, target) in [("completed", 100), ("faulted", 30), ("cancelled", 100)] {
        let metrics = tmp.path().join(format!("{status}.json"));
        let mut input: Value =
            serde_json::from_slice(&fs::read(fixture.join("task.json")).unwrap()).unwrap();
        input["actions"][0]["parameters"]["position"] = json!(target);
        fs::write(&task, input.to_string()).unwrap();
        let run = |benchmark: bool| {
            let mut command = Command::new(env!("CARGO_BIN_EXE_forma-service"));
            command
                .arg("execute")
                .arg(fixture.join("machine-package.json"))
                .arg(&task);
            if benchmark {
                command.arg("--benchmark-out").arg(&metrics);
            }
            if status == "cancelled" {
                command.args(["--cancel-after-ms", "20"]);
            }
            let output = command.output().unwrap();
            let mut report: Value = serde_json::from_slice(&output.stdout)
                .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&output.stderr)));
            assert_eq!(output.status.success(), status == "completed");
            assert_eq!(report["status"], status);
            let wall = report
                .as_object_mut()
                .unwrap()
                .remove("wall_seconds")
                .unwrap();
            if benchmark {
                let profile: Value = serde_json::from_slice(&fs::read(&metrics).unwrap()).unwrap();
                assert_eq!(
                    profile["report_sha256"],
                    format!("{:x}", Sha256::digest(&output.stdout))
                );
                assert_eq!(profile["status"], status);
                assert_eq!(profile["render_s"], 0.0);
                assert_eq!(profile["simulated_s"], report["feedback"]["time_s"]);
                let steps = profile["steps"].as_u64().unwrap();
                let dt = profile["timestep_s"].as_f64().unwrap();
                assert!(
                    (steps as f64 * dt - profile["simulated_s"].as_f64().unwrap()).abs() < 1e-9
                );
                let seconds = |key: &str| profile[key].as_f64().unwrap();
                assert!(seconds("solver_s") > 0. && seconds("solver_s") <= seconds("wall_s"));
                assert!(seconds("wall_s") <= wall.as_f64().unwrap());
                assert!(
                    (seconds("solver_s") - seconds("mj_step_s") - seconds("mj_forward_s")).abs()
                        < 1e-9
                );
            }
            report
        };
        assert_eq!(run(false), run(true));
    }
}

#[test]
fn benchmark_output_cannot_clobber_the_task() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/feedback-transfer");
    let tmp = tempfile::tempdir().unwrap();
    let task = tmp.path().join("task.json");
    let input = fs::read(fixture.join("task.json")).unwrap();
    fs::write(&task, &input).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_forma-service"))
        .arg("execute")
        .arg(fixture.join("machine-package.json"))
        .arg(&task)
        .args(["--cancel-after-ms", "20", "--benchmark-out"])
        .arg(&task)
        .output()
        .unwrap();
    assert!(!output.status.success() && output.stdout.is_empty());
    assert_eq!(fs::read(task).unwrap(), input);
}
