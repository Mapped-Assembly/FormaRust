use forma_core::execution::{ActionRequest, Execution, Feedback, Physics};
use forma_core::Error;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

struct Engine {
    time: f64,
    force: [f64; 2],
    translation: f64,
    angle: f64,
    world_angle: f64,
    telemetry: bool,
    malformed_rotation: bool,
    depth: f64,
    controls: Vec<BTreeMap<String, f64>>,
}
impl Engine {
    fn new() -> Self {
        Self {
            time: 0.0,
            force: [1.0; 2],
            translation: 0.0,
            angle: 0.0,
            world_angle: 0.0,
            telemetry: true,
            malformed_rotation: false,
            depth: 0.0,
            controls: vec![],
        }
    }
    fn feedback(&self) -> Feedback {
        let mut observations = BTreeMap::from([
            ("max_penetration_mm".into(), self.depth),
            ("contact_pairs_complete".into(), f64::from(self.telemetry)),
            (
                "body_contact_pairs_complete".into(),
                f64::from(self.telemetry),
            ),
            ("body_contact:[\"left\",\"part\"]".into(), self.force[0]),
            ("body_contact:[\"part\",\"right\"]".into(), self.force[1]),
        ]);
        for body in ["left", "right", "part"] {
            let t = if body == "part" {
                self.translation
            } else {
                0.0
            };
            let world = self.world_angle.to_radians();
            for (key, value) in [
                ("x_mm", t * world.cos()),
                ("y_mm", t * world.sin()),
                ("z_mm", 0.0),
            ] {
                observations.insert(format!("body:{body}:{key}"), value);
            }
            let angle =
                (self.world_angle + if body == "part" { self.angle } else { 0.0 }).to_radians();
            let (s, c) = angle.sin_cos();
            for (i, value) in [c, -s, 0.0, s, c, 0.0, 0.0, 0.0, 1.0].iter().enumerate() {
                observations.insert(format!("body:{body}:rotation_{i}"), *value);
            }
        }
        if self.malformed_rotation {
            observations.insert("body:part:rotation_8".into(), -1.0);
        }
        Feedback {
            time_s: self.time,
            positions: self
                .controls
                .last()
                .cloned()
                .unwrap_or(BTreeMap::from([("jaw".into(), 10.0), ("arm".into(), 0.0)])),
            observations,
            fault: None,
            joints: vec![],
        }
    }
}
impl Physics for Engine {
    fn step(&mut self, controls: &BTreeMap<String, f64>) -> Result<Feedback, Error> {
        self.time += 0.01;
        self.controls.push(controls.clone());
        Ok(self.feedback())
    }
}
fn build(engine: &Engine) -> Execution {
    let definition = json!({"machine_id":"test","axes":[
        {"axis_id":"jaw","minimum":0.0,"maximum":10.0,"neutral":10.0,"max_rate":10.0},
        {"axis_id":"arm","minimum":0.0,"maximum":10.0,"neutral":0.0,"max_rate":10.0}]});
    let policy = json!({"maximum_force_n":2.0,"approach_rate_fraction":0.5,
        "unload_rate_fraction":1.0,"penetration_stop_fraction":0.75,"opening_targets":{"jaw":10.0},
        "hold":{"minimum_hold_force_n":0.8,"reference_body":"left","slip_warning_mm":1.0,
            "slip_loss_mm":3.0,"slip_warning_deg":5.0,"slip_loss_deg":15.0,"loss_dwell_s":0.05}});
    let completion = json!({"source":"simulated","positions":false,"tolerance":0.01,
        "conditions":[],"dwell_s":0.02,"timeout_s":2.0,"bilateral":{
            "jaw_groups":[["left"],["right"]],"objects":["part"],"minimum_force_n":0.1},
        "contact_control":policy});
    let config = json!({"format":"forma.mujoco-joints","version":1,"definition":definition,
        "physical_limits":{"penetration_mm":3.0,"joint_linear_mm":1.0,"joint_angular_degree":1.0},
        "contact_control":{"close":policy}});
    let pin = format!("{:x}", Sha256::digest(serde_json::to_vec(&config).unwrap()));
    let ordinary = json!({"source":"simulated","positions":true,"tolerance":0.01,
        "conditions":[],"dwell_s":0.02,"timeout_s":2.0});
    let package = json!({"format":"forma.machine-package","version":1,"definition":definition,
        "adapter":{"configuration_sha256":pin},"actions":[
        {"action_id":"close","handler":"grip","parameters":{},"parameter_axes":{},
            "targets":{"jaw":0.0},"rates":{"jaw":10.0},"tool_parameters":[],"completion":completion},
        {"action_id":"open","handler":"move","parameters":{},"parameter_axes":{},
            "targets":{"jaw":10.0},"rates":{"jaw":10.0},"tool_parameters":[],"completion":ordinary},
        {"action_id":"move","handler":"move","parameters":{},"parameter_axes":{},
            "targets":{"arm":5.0},"rates":{"arm":10.0},"tool_parameters":[],"completion":ordinary}]});
    Execution::interactive(
        &package,
        &config,
        0.01,
        engine.feedback(),
        "epoch".into(),
        BTreeSet::from(["jaw".into(), "arm".into()]),
        BTreeSet::from(["close".into(), "open".into(), "move".into()]),
    )
    .unwrap()
}
fn dispatch(runtime: &mut Execution, action: &str) {
    let revision = runtime.snapshot()["runtime_revision"].as_u64().unwrap();
    runtime
        .dispatch(ActionRequest {
            request_id: format!("{action}-{revision}"),
            epoch: "epoch".into(),
            expected_revision: revision,
            action_id: action.into(),
            parameters: BTreeMap::new(),
        })
        .unwrap();
}
fn held() -> (Execution, Engine) {
    let mut engine = Engine::new();
    engine.force = [0.2; 2];
    let mut runtime = build(&engine);
    dispatch(&mut runtime, "close");
    runtime.advance(0.1, &mut engine).unwrap();
    assert!(runtime.grasp_hold_report().is_none());
    engine.force = [1.0; 2];
    runtime.advance(0.1, &mut engine).unwrap();
    assert_eq!(runtime.grasp_hold_report().unwrap()["status"], "holding");
    (runtime, engine)
}
fn hold(runtime: &Execution) -> Value {
    runtime.grasp_hold_report().unwrap().clone()
}

#[test]
fn regulates_force_during_arm_movement_and_waiting() {
    let (mut runtime, mut engine) = held();
    let before = engine.controls.last().unwrap()["jaw"];
    engine.force = [0.3; 2];
    dispatch(&mut runtime, "move");
    runtime.advance(0.1, &mut engine).unwrap();
    assert!(engine.controls.last().unwrap()["jaw"] < before);
    assert!(engine.controls.last().unwrap()["arm"] > 0.0);
    assert_eq!(hold(&runtime)["status"], "correcting_force");
    engine.force = [1.0; 2];
    for _ in 0..6 {
        runtime.advance(0.1, &mut engine).unwrap();
    }
    let before = engine.controls.last().unwrap()["jaw"];
    engine.force = [3.0; 2];
    runtime.wait(0.05, &mut engine).unwrap();
    assert!(engine.controls.last().unwrap()["jaw"] > before);
    assert_eq!(hold(&runtime)["status"], "unloading");
    assert!(engine
        .controls
        .windows(2)
        .all(|w| (w[1]["jaw"] - w[0]["jaw"]).abs() <= 0.10000001));
}

#[test]
fn translation_warning_corrects_and_loss_latches_until_regrasp() {
    let (mut runtime, mut engine) = held();
    engine.translation = 1.5;
    let before = engine.controls.last().unwrap()["jaw"];
    runtime.wait(0.03, &mut engine).unwrap();
    assert_eq!(hold(&runtime)["status"], "slip_warning");
    assert!(engine.controls.last().unwrap()["jaw"] < before);
    engine.translation = 3.5;
    runtime.wait(0.02, &mut engine).unwrap();
    assert_eq!(hold(&runtime)["status"], "grasp_lost");
    engine.translation = 0.0;
    engine.force = [0.3; 2];
    let before = engine.controls.last().unwrap()["jaw"];
    runtime.wait(0.03, &mut engine).unwrap();
    assert_eq!(hold(&runtime)["loss_latched"], true);
    assert_eq!(engine.controls.last().unwrap()["jaw"], before);
    dispatch(&mut runtime, "open");
    assert!(runtime.grasp_hold_report().is_none());
    for _ in 0..12 {
        runtime.advance(0.1, &mut engine).unwrap();
    }
    engine.force = [1.0; 2];
    dispatch(&mut runtime, "close");
    runtime.advance(0.1, &mut engine).unwrap();
    assert_eq!(hold(&runtime)["status"], "holding");
}

#[test]
fn rotational_slip_is_relative_and_latched() {
    let (mut runtime, mut engine) = held();
    engine.world_angle = 75.0;
    runtime.wait(0.02, &mut engine).unwrap();
    assert!(hold(&runtime)["relative_rotation_deg"].as_f64().unwrap() < 1e-5);
    engine.angle = 8.0;
    runtime.wait(0.03, &mut engine).unwrap();
    assert_eq!(hold(&runtime)["status"], "slip_warning");
    assert!((hold(&runtime)["relative_rotation_deg"].as_f64().unwrap() - 8.0).abs() < 1e-5);
    engine.angle = 20.0;
    runtime.wait(0.02, &mut engine).unwrap();
    assert_eq!(hold(&runtime)["status"], "grasp_lost");
    engine.angle = 0.0;
    runtime.wait(0.02, &mut engine).unwrap();
    assert_eq!(hold(&runtime)["status"], "grasp_lost");
}

#[test]
fn unknown_telemetry_unloads_then_latches_loss() {
    let (mut runtime, mut engine) = held();
    let before = engine.controls.last().unwrap()["jaw"];
    engine.telemetry = false;
    runtime.wait(0.03, &mut engine).unwrap();
    assert_eq!(hold(&runtime)["status"], "telemetry_unknown");
    assert!(engine.controls.last().unwrap()["jaw"] > before);
    runtime.wait(0.08, &mut engine).unwrap();
    assert_eq!(hold(&runtime)["status"], "grasp_lost");
    engine.telemetry = true;
    runtime.wait(0.02, &mut engine).unwrap();
    assert_eq!(hold(&runtime)["loss_latched"], true);
}

#[test]
fn malformed_rotation_is_unknown_not_zero_slip() {
    let (mut runtime, mut engine) = held();
    engine.malformed_rotation = true;
    runtime.wait(0.02, &mut engine).unwrap();
    assert_eq!(hold(&runtime)["status"], "telemetry_unknown");
    assert!(hold(&runtime)["relative_rotation_deg"].is_null());
}

#[test]
fn nonzero_baseline_is_rigid_motion_invariant_and_rotation_wraps_at_pi() {
    let mut engine = Engine::new();
    engine.translation = 4.0;
    engine.angle = 179.0;
    let mut runtime = build(&engine);
    dispatch(&mut runtime, "close");
    runtime.advance(0.1, &mut engine).unwrap();
    engine.world_angle = 120.0;
    engine.angle = -179.0;
    runtime.wait(0.02, &mut engine).unwrap();
    assert!(hold(&runtime)["relative_translation_mm"].as_f64().unwrap() < 1e-8);
    assert!((hold(&runtime)["relative_rotation_deg"].as_f64().unwrap() - 2.0).abs() < 1e-5);
    assert_eq!(hold(&runtime)["status"], "holding");
}

#[test]
fn interrupted_contact_recovers_before_dwell_but_hard_fault_stops() {
    let (mut runtime, mut engine) = held();
    engine.force = [0.0; 2];
    runtime.wait(0.02, &mut engine).unwrap();
    assert_eq!(hold(&runtime)["status"], "contact_interrupted");
    engine.force = [1.0; 2];
    runtime.wait(0.02, &mut engine).unwrap();
    assert_eq!(hold(&runtime)["status"], "holding");
    engine.depth = 3.1;
    assert!(runtime.wait(0.02, &mut engine).is_err());
    assert!(runtime.grasp_hold_report().is_none());
    let steps = engine.controls.len();
    assert!(runtime.wait(0.02, &mut engine).is_err());
    assert_eq!(engine.controls.len(), steps);
}
