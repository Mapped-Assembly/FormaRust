use forma_core::{
    execution::{ActionRequest, Execution, Feedback, Physics},
    Error,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

fn feedback(time_s: f64, depth: f64) -> Feedback {
    Feedback {
        time_s,
        positions: BTreeMap::from([("axis".into(), 0.0)]),
        observations: BTreeMap::from([
            ("max_penetration_mm".into(), depth),
            ("penetration_pairs_complete".into(), 1.0),
            ("penetration_pair_mm:[\"jaw\",\"payload\"]".into(), depth),
            ("contact:[\"jaw\",\"payload\"]".into(), 12.0),
        ]),
        fault: None,
        joints: vec![],
    }
}

fn runtime() -> Execution {
    let definition = json!({"machine_id":"diagnostic-test","axes":[
        {"axis_id":"axis","minimum":0.0,"maximum":10.0,"neutral":0.0,"max_rate":10.0}
    ]});
    let config = json!({"format":"forma.mujoco-joints","version":1,"definition":definition,
        "physical_limits":{"penetration_mm":3.0,"joint_linear_mm":1.0,"joint_angular_degree":1.0}});
    let pin = format!("{:x}", Sha256::digest(serde_json::to_vec(&config).unwrap()));
    let package = json!({"format":"forma.machine-package","version":1,"definition":definition,
        "adapter":{"configuration_sha256":pin},"actions":[{
            "action_id":"move","handler":"move","parameters":{},"parameter_axes":{},
            "targets":{"axis":1.0},"rates":{"axis":10.0},"tool_parameters":[],
            "completion":{"source":"simulated","positions":true,"tolerance":0.01,
            "conditions":[],"dwell_s":0.0,"timeout_s":1.0}
        }]});
    Execution::interactive(
        &package, &config, 0.01, feedback(0.0, 0.0), "epoch".into(),
        BTreeSet::from(["axis".into()]), BTreeSet::from(["move".into()]),
    ).unwrap()
}

struct OneSample(Feedback, usize);
impl Physics for OneSample {
    fn step(&mut self, _: &BTreeMap<String, f64>) -> Result<Feedback, Error> {
        self.1 += 1;
        Ok(self.0.clone())
    }
}

fn dispatch(runtime: &mut Execution) -> Value {
    runtime.dispatch(ActionRequest {
        request_id: "request".into(), epoch: "epoch".into(),
        expected_revision: 0, action_id: "move".into(), parameters: BTreeMap::new(),
    }).unwrap()
}

#[test]
fn rejected_contact_sample_is_diagnostic_only_and_fault_is_terminal() {
    let mut runtime = runtime();
    dispatch(&mut runtime);
    let mut engine = OneSample(feedback(0.01, 3.25), 0);
    assert!(runtime.advance(0.01, &mut engine).is_err());
    let snapshot = runtime.snapshot();
    let diagnostic = runtime.fault_diagnostic().unwrap();
    assert_eq!(diagnostic["code"], "penetration_limit");
    assert_eq!(diagnostic["sample_time_s"], 0.01);
    assert_eq!(diagnostic["last_valid_time_s"], 0.0);
    assert_eq!(diagnostic["fault_revision"], snapshot["runtime_revision"]);
    assert_eq!(diagnostic["request_id"], "request");
    assert_eq!(diagnostic["action_id"], "move");
    assert_eq!(diagnostic["feedback_valid"], false);
    assert_eq!(diagnostic["penetration"]["measured_max_mm"], 3.25);
    assert_eq!(diagnostic["penetration"]["limit_mm"], 3.0);
    assert_eq!(diagnostic["penetration"]["violating_pairs"][0]["geometry_pair"], json!(["jaw","payload"]));
    assert_eq!(diagnostic["penetration"]["violating_pairs"][0]["normal_force_n"], 12.0);
    assert_eq!(snapshot["requests"][0]["fault_diagnostic"], *diagnostic);
    assert_eq!(snapshot["feedback"]["time_s"], 0.0);
    assert!(runtime.observation_feedback().is_err());
    let scoped = runtime.scoped_fault_diagnostic(&BTreeSet::from(["jaw".into()])).unwrap();
    assert_eq!(scoped["penetration"]["violating_pairs"], json!([]));
    assert_eq!(scoped["penetration"]["withheld_pair_count"], 1);
    assert!(runtime.start().is_err());
    assert!(runtime.wait(0.01, &mut engine).is_err());
    runtime.advance(0.01, &mut engine).unwrap();
    assert_eq!(engine.1, 1);
}

#[test]
fn wait_fault_without_pair_telemetry_remains_terminal_and_unknown() {
    let mut runtime = runtime();
    let mut sample = feedback(0.01, 4.0);
    sample.observations.retain(|k, _| k == "max_penetration_mm");
    let mut engine = OneSample(sample, 0);
    assert!(runtime.wait(0.01, &mut engine).is_err());
    let diagnostic = runtime.fault_diagnostic().unwrap();
    assert!(diagnostic["request_id"].is_null());
    assert!(diagnostic["action_id"].is_null());
    assert_eq!(diagnostic["penetration"]["pair_telemetry_complete"], false);
    assert_eq!(diagnostic["penetration"]["violating_pairs"], json!([]));
    assert!(runtime.observation_feedback().is_err());
}

#[test]
fn nonviolating_contact_does_not_create_fault() {
    let mut runtime = runtime();
    let mut engine = OneSample(feedback(0.01, 3.0), 0);
    runtime.wait(0.01, &mut engine).unwrap();
    assert!(runtime.fault_diagnostic().is_none());
    assert_eq!(runtime.observation_feedback().unwrap().time_s, 0.01);
}

#[test]
fn joint_violation_is_measured_in_declared_units() {
    let mut runtime = runtime();
    let mut sample = feedback(0.01, 0.0);
    sample.joints.push([0.012, 0.0, 0.01, 0.001]);
    let mut engine = OneSample(sample, 0);
    assert!(runtime.wait(0.01, &mut engine).is_err());
    let diagnostic = runtime.fault_diagnostic().unwrap();
    assert_eq!(diagnostic["code"], "joint_excursion_limit");
    let joint = &diagnostic["joint_violations"][0];
    assert_eq!(joint["unit"], "mm");
    assert!((joint["excursion"].as_f64().unwrap() - 2.0).abs() < 1e-9);
    let scoped = runtime.scoped_fault_diagnostic(&BTreeSet::new()).unwrap();
    assert!(scoped.get("joint_violations").is_none());
    assert_eq!(scoped["joint_details_withheld"], true);
}
