use forma_core::execution::{ActionRequest, Execution, Feedback, Physics};
use forma_core::Error;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

fn feedback(time_s: f64, forces: [f64; 2], depth: f64, complete: bool) -> Feedback {
    Feedback {
        time_s,
        positions: BTreeMap::from([("jaw".into(), 0.0)]),
        observations: BTreeMap::from([
            ("max_penetration_mm".into(), depth),
            (
                "contact_pairs_complete".into(),
                f64::from(u8::from(complete)),
            ),
            (
                "body_contact_pairs_complete".into(),
                f64::from(u8::from(complete)),
            ),
            ("body:left:x_mm".into(), 0.0),
            ("body:right:x_mm".into(), 0.0),
            ("body:part:x_mm".into(), 0.0),
            ("body_contact:[\"left\",\"part\"]".into(), forces[0]),
            ("body_contact:[\"part\",\"right\"]".into(), forces[1]),
        ]),
        fault: None,
        joints: vec![],
    }
}

fn build(regulated: bool, mismatched: bool) -> Result<Execution, Error> {
    build_with(regulated, mismatched, |_, _| {})
}
fn build_with(
    regulated: bool,
    mismatched: bool,
    edit: impl FnOnce(&mut Value, &mut Feedback),
) -> Result<Execution, Error> {
    let definition = json!({"machine_id":"test","axes":[
        {"axis_id":"jaw","minimum":0.0,"maximum":10.0,"neutral":10.0,"max_rate":10.0}
    ]});
    let policy = json!({"maximum_force_n":2.0,"approach_rate_fraction":0.5,
        "unload_rate_fraction":1.0,"penetration_stop_fraction":0.75,"opening_targets":{"jaw":10.0}});
    let mut config = json!({"format":"forma.mujoco-joints","version":1,"definition":definition,
        "physical_limits":{"penetration_mm":3.0,"joint_linear_mm":1.0,"joint_angular_degree":1.0}});
    let mut completion = json!({"source":"simulated","positions":false,"tolerance":0.01,
        "conditions":[],"dwell_s":0.02,"timeout_s":2.0,"bilateral":{
            "jaw_groups":[["left"],["right"]],"objects":["part"],"minimum_force_n":0.1}});
    if regulated {
        config["contact_control"] = json!({"close":policy});
        completion["contact_control"] = policy;
        if mismatched {
            completion["contact_control"]["maximum_force_n"] = json!(4.0);
        }
    }
    let mut initial = feedback(0.0, [0.0; 2], 0.0, true);
    edit(&mut completion, &mut initial);
    if regulated && !mismatched {
        config["contact_control"]["close"] = completion["contact_control"].clone();
    }
    let pin = format!("{:x}", Sha256::digest(serde_json::to_vec(&config).unwrap()));
    let package = json!({"format":"forma.machine-package","version":1,"definition":definition,
        "adapter":{"configuration_sha256":pin},"actions":[{
        "action_id":"close","handler":"grip","parameters":{},"parameter_axes":{},
        "targets":{"jaw":0.0},"rates":{"jaw":10.0},"tool_parameters":[],
        "completion":completion}]});
    Execution::interactive(
        &package,
        &config,
        0.01,
        initial,
        "epoch".into(),
        BTreeSet::from(["jaw".into()]),
        BTreeSet::from(["close".into()]),
    )
}
fn start(runtime: &mut Execution) {
    runtime
        .dispatch(ActionRequest {
            request_id: "close-1".into(),
            epoch: "epoch".into(),
            expected_revision: 0,
            action_id: "close".into(),
            parameters: BTreeMap::new(),
        })
        .unwrap();
}
struct Engine {
    time: f64,
    forces: [f64; 2],
    depth: f64,
    complete: bool,
    controls: Vec<f64>,
    extra: BTreeMap<String, f64>,
}
impl Engine {
    fn new() -> Self {
        Self {
            time: 0.0,
            forces: [0.0; 2],
            depth: 0.0,
            complete: true,
            controls: vec![],
            extra: BTreeMap::new(),
        }
    }
}
impl Physics for Engine {
    fn step(&mut self, controls: &BTreeMap<String, f64>) -> Result<Feedback, Error> {
        self.time += 0.01;
        self.controls.push(controls["jaw"]);
        let mut result = feedback(self.time, self.forces, self.depth, self.complete);
        result.observations.extend(self.extra.clone());
        Ok(result)
    }
}
#[test]
fn holds_bilateral_contact_before_fixed_endpoint() {
    let mut runtime = build(true, false).unwrap();
    start(&mut runtime);
    let mut engine = Engine::new();
    runtime.advance(0.05, &mut engine).unwrap();
    engine.forces = [0.5, 0.5];
    runtime.advance(0.01, &mut engine).unwrap();
    let held = *engine.controls.last().unwrap();
    runtime.advance(0.05, &mut engine).unwrap();
    assert!(held > 0.0);
    assert_eq!(*engine.controls.last().unwrap(), held);
    let snapshot = runtime.snapshot();
    assert_eq!(snapshot["requests"][0]["status"], "completed");
    assert_eq!(
        snapshot["requests"][0]["contact_control"]["last_sample_bilateral"],
        true
    );
}
#[test]
fn unloads_on_force_penetration_and_missing_telemetry() {
    let mut runtime = build(true, false).unwrap();
    start(&mut runtime);
    let mut engine = Engine::new();
    runtime.advance(0.1, &mut engine).unwrap();
    engine.forces = [3.0, 0.0];
    runtime.advance(0.01, &mut engine).unwrap();
    let before = *engine.controls.last().unwrap();
    runtime.advance(0.01, &mut engine).unwrap();
    assert!(*engine.controls.last().unwrap() > before);
    engine.forces = [0.0; 2];
    engine.depth = 2.5;
    runtime.advance(0.02, &mut engine).unwrap();
    let after = *engine.controls.last().unwrap();
    assert!(after >= before);
    engine.depth = 0.0;
    engine.complete = false;
    runtime.advance(0.02, &mut engine).unwrap();
    assert!(*engine.controls.last().unwrap() >= after);
    assert!(engine
        .controls
        .windows(2)
        .all(|w| (w[1] - w[0]).abs() <= 0.10000001));
}
#[test]
fn hard_guard_remains_terminal() {
    let mut runtime = build(true, false).unwrap();
    start(&mut runtime);
    let mut engine = Engine::new();
    engine.depth = 3.01;
    assert!(runtime.advance(0.01, &mut engine).is_err());
    assert_eq!(runtime.snapshot()["status"], "faulted");
    assert!(runtime.observation_feedback().is_err());
    let m = runtime.snapshot()["requests"][0]["closure_measurements"].clone();
    assert_eq!(m["includes_rejected_sample"], true);
    assert_eq!(m["peak_sampled_penetration_mm"], 3.01);
}
#[test]
fn legacy_closure_still_reaches_fixed_target_before_completion() {
    let mut runtime = build(false, false).unwrap();
    start(&mut runtime);
    let mut engine = Engine::new();
    engine.forces = [0.5; 2];
    runtime.advance(0.1, &mut engine).unwrap();
    assert_eq!(runtime.snapshot()["status"], "running");
    assert!((*engine.controls.last().unwrap() - 9.0).abs() < 1e-9);
}
#[test]
fn unpinned_policy_is_rejected() {
    assert!(build(true, true).is_err());
}

#[test]
fn integer_policy_numbers_match_equivalent_typed_machine_policy() {
    assert!(build_with(true, false, |c, _| {
        c["contact_control"]["maximum_force_n"] = json!(2);
        c["contact_control"]["opening_targets"]["jaw"] = json!(10);
    })
    .is_ok());
}
#[test]
fn empty_grasp_times_out_without_claiming_success() {
    let mut runtime = build(true, false).unwrap();
    start(&mut runtime);
    let mut engine = Engine::new();
    for _ in 0..35 {
        runtime.advance(0.1, &mut engine).unwrap();
    }
    let snapshot = runtime.snapshot();
    assert_eq!(snapshot["status"], "waiting_for_action");
    assert_eq!(snapshot["requests"][0]["status"], "timed_out");
    assert_eq!(
        snapshot["requests"][0]["contact_control"]["last_sample_bilateral"],
        false
    );
    assert_eq!(*engine.controls.last().unwrap(), 10.0);
    assert_eq!(
        snapshot["requests"][0]["contact_control"]["opening_controls_applied"],
        true
    );
}

#[test]
fn ambiguous_objects_and_unexpected_contacts_unload_without_completion() {
    for ambiguous in [true, false] {
        let mut runtime = build_with(true, false, |c, f| {
            if ambiguous {
                c["bilateral"]["objects"] = json!(["part", "other"]);
                f.observations.insert("body:other:x_mm".into(), 0.0);
            }
        })
        .unwrap();
        start(&mut runtime);
        let mut engine = Engine::new();
        if ambiguous {
            engine.extra.insert("body:other:x_mm".into(), 0.0);
        }
        runtime.advance(0.1, &mut engine).unwrap();
        let before = *engine.controls.last().unwrap();
        engine.forces = [0.5, 0.5];
        if ambiguous {
            engine
                .extra
                .insert("body_contact:[\"left\",\"other\"]".into(), 0.5);
            engine
                .extra
                .insert("body_contact:[\"other\",\"right\"]".into(), 0.0);
        } else {
            engine
                .extra
                .insert("body_contact:[\"left\",\"support\"]".into(), 0.01);
        }
        runtime.advance(0.1, &mut engine).unwrap();
        assert_eq!(runtime.snapshot()["status"], "running");
        assert!(*engine.controls.last().unwrap() > before);
    }
}

#[test]
fn loss_of_contact_resets_sustained_dwell() {
    let mut runtime = build_with(true, false, |c, _| c["dwell_s"] = json!(0.1)).unwrap();
    start(&mut runtime);
    let mut engine = Engine::new();
    engine.forces = [0.5; 2];
    runtime.advance(0.08, &mut engine).unwrap();
    engine.forces = [0.0; 2];
    runtime.advance(0.01, &mut engine).unwrap();
    engine.forces = [0.5; 2];
    runtime.advance(0.08, &mut engine).unwrap();
    assert_eq!(runtime.snapshot()["status"], "running");
    runtime.advance(0.05, &mut engine).unwrap();
    assert_eq!(runtime.snapshot()["requests"][0]["status"], "completed");
}

#[test]
fn malformed_or_negative_contact_telemetry_never_completes() {
    for (key, value) in [
        ("body_contact:bad", 1.0),
        ("body_contact:[\"left\",\"support\"]", -1.0),
    ] {
        let mut runtime = build(true, false).unwrap();
        start(&mut runtime);
        let mut engine = Engine::new();
        engine.forces = [0.5; 2];
        engine.extra.insert(key.into(), value);
        runtime.advance(0.1, &mut engine).unwrap();
        assert_eq!(runtime.snapshot()["status"], "running");
        assert_eq!(*engine.controls.last().unwrap(), 10.0);
    }
}

#[test]
fn fault_during_timeout_release_is_terminal_and_never_resumes() {
    let mut runtime = build(true, false).unwrap();
    start(&mut runtime);
    let mut engine = Engine::new();
    for _ in 0..20 {
        runtime.advance(0.1, &mut engine).unwrap();
    }
    engine.depth = 3.1;
    assert!(runtime.advance(0.01, &mut engine).is_err());
    let count = engine.controls.len();
    assert!(runtime.wait(0.1, &mut engine).is_err());
    runtime.advance(0.1, &mut engine).unwrap();
    assert_eq!(engine.controls.len(), count);
    assert_eq!(runtime.snapshot()["requests"][0]["status"], "faulted");
}

#[test]
fn incomplete_telemetry_times_out_open_and_idle_wait_cannot_reclose() {
    let mut runtime = build(true, false).unwrap();
    start(&mut runtime);
    let mut engine = Engine::new();
    runtime.advance(0.1, &mut engine).unwrap();
    engine.complete = false;
    for _ in 0..35 {
        runtime.advance(0.1, &mut engine).unwrap();
    }
    assert_eq!(runtime.snapshot()["requests"][0]["status"], "timed_out");
    runtime.wait(0.1, &mut engine).unwrap();
    assert_eq!(*engine.controls.last().unwrap(), 10.0);
}

#[test]
fn release_deadline_is_terminal_if_declared_unload_rate_is_too_slow() {
    let mut runtime = build_with(true, false, |c, _| {
        c["contact_control"]["unload_rate_fraction"] = json!(0.001);
    })
    .unwrap();
    start(&mut runtime);
    let mut engine = Engine::new();
    let mut fault = false;
    for _ in 0..325 {
        if runtime.advance(0.1, &mut engine).is_err() {
            fault = true;
            break;
        }
    }
    assert!(fault);
    let report = &runtime.snapshot()["requests"][0]["contact_control"];
    assert!(runtime.fault_diagnostic().is_none());
    assert_eq!(report["release_accepted_steps"], 3000);
    assert_eq!(report["opening_controls_applied"], false);
    assert_eq!(runtime.snapshot()["status"], "faulted");
    assert!(runtime.wait(0.1, &mut engine).is_err());
}

#[test]
fn cancelled_regulated_closure_never_steps_or_accepts_recovery() {
    let mut runtime = build(true, false).unwrap();
    start(&mut runtime);
    let mut engine = Engine::new();
    runtime.advance(0.1, &mut engine).unwrap();
    runtime.cancel();
    let count = engine.controls.len();
    runtime.advance(0.1, &mut engine).unwrap();
    assert!(runtime.wait(0.1, &mut engine).is_err());
    assert_eq!(engine.controls.len(), count);
    assert_eq!(runtime.snapshot()["requests"][0]["status"], "cancelled");
}

#[test]
fn slow_unload_uses_remaining_control_travel_and_accepts_the_final_sample() {
    let mut runtime = build_with(true, false, |c, _| {
        c["contact_control"]["unload_rate_fraction"] = json!(0.25);
    })
    .unwrap();
    start(&mut runtime);
    let mut engine = Engine::new();
    for _ in 0..40 {
        runtime.advance(0.1, &mut engine).unwrap();
    }
    assert!(runtime.is_running());
    engine.forces = [0.5; 2];
    for _ in 0..25 {
        runtime.advance(0.1, &mut engine).unwrap();
    }
    let receipt = &runtime.snapshot()["requests"][0];
    assert_eq!(receipt["status"], "timed_out");
    let report = &receipt["contact_control"];
    let accepted = report["release_accepted_steps"].as_u64().unwrap();
    let limit = report["release_step_limit"].as_u64().unwrap();
    assert!((398..=399).contains(&accepted));
    assert!((accepted..=400).contains(&limit));
    assert_eq!(report["opening_controls_applied"], true);
    assert_eq!(engine.controls.last(), Some(&10.0));
    runtime.wait(0.1, &mut engine).unwrap();
    assert_eq!(engine.controls.last(), Some(&10.0));
}

#[test]
fn rejected_opening_sample_does_not_confirm_release() {
    let mut runtime = build_with(true, false, |c, _| {
        c["timeout_s"] = json!(0.04);
    })
    .unwrap();
    start(&mut runtime);
    let mut engine = Engine::new();
    runtime.advance(0.04, &mut engine).unwrap();
    engine.depth = 3.1;
    assert!(runtime.advance(0.01, &mut engine).is_err());
    assert_eq!(engine.controls.last(), Some(&10.0));
    let receipt = &runtime.snapshot()["requests"][0];
    assert_eq!(receipt["status"], "faulted");
    assert_eq!(
        receipt["contact_control"]["opening_controls_applied"],
        false
    );
    assert_eq!(receipt["contact_control"]["release_accepted_steps"], 1);
}
