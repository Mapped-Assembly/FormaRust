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
            ("contact_pairs_complete".into(), f64::from(u8::from(complete))),
            ("body_contact_pairs_complete".into(), f64::from(u8::from(complete))),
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
        if mismatched {completion["contact_control"]["maximum_force_n"]=json!(4.0);}
    }
    let pin = format!("{:x}",Sha256::digest(serde_json::to_vec(&config).unwrap()));
    let package = json!({"format":"forma.machine-package","version":1,"definition":definition,
        "adapter":{"configuration_sha256":pin},"actions":[{
        "action_id":"close","handler":"grip","parameters":{},"parameter_axes":{},
        "targets":{"jaw":0.0},"rates":{"jaw":10.0},"tool_parameters":[],
        "completion":completion}]});
    Execution::interactive(&package,&config,0.01,feedback(0.0,[0.0;2],0.0,true),
        "epoch".into(),BTreeSet::from(["jaw".into()]),BTreeSet::from(["close".into()]))
}
fn start(runtime: &mut Execution) {
    runtime.dispatch(ActionRequest{request_id:"close-1".into(),epoch:"epoch".into(),
        expected_revision:0,action_id:"close".into(),parameters:BTreeMap::new()}).unwrap();
}
struct Engine {
    time: f64,
    forces: [f64;2],
    depth:f64,
    complete:bool,
    controls:Vec<f64>,
}
impl Engine {
    fn new()->Self {Self{time:0.0,forces:[0.0;2],depth:0.0,complete:true,controls:vec![]}}
}
impl Physics for Engine {
    fn step(&mut self, controls:&BTreeMap<String,f64>)->Result<Feedback,Error>{
        self.time+=0.01;
        self.controls.push(controls["jaw"]);
        Ok(feedback(self.time,self.forces,self.depth,self.complete))
    }
}
#[test]
fn holds_bilateral_contact_before_fixed_endpoint() {
    let mut runtime=build(true,false).unwrap();
    start(&mut runtime);
    let mut engine=Engine::new();
    runtime.advance(0.05,&mut engine).unwrap();
    engine.forces=[0.5,0.5];
    runtime.advance(0.01,&mut engine).unwrap();
    let held=*engine.controls.last().unwrap();
    runtime.advance(0.05,&mut engine).unwrap();
    assert!(held>0.0);
    assert_eq!(*engine.controls.last().unwrap(),held);
    let snapshot=runtime.snapshot();
    assert_eq!(snapshot["requests"][0]["status"],"completed");
    assert_eq!(snapshot["requests"][0]["contact_control"]["last_sample_bilateral"],true);
}
#[test]
fn unloads_on_force_penetration_and_missing_telemetry() {
    let mut runtime=build(true,false).unwrap();
    start(&mut runtime);
    let mut engine=Engine::new();
    runtime.advance(0.1,&mut engine).unwrap();
    engine.forces=[3.0,0.0];
    runtime.advance(0.01,&mut engine).unwrap();
    let before=*engine.controls.last().unwrap();
    runtime.advance(0.01,&mut engine).unwrap();
    assert!(*engine.controls.last().unwrap()>before);
    engine.forces=[0.0;2];engine.depth=2.5;
    runtime.advance(0.02,&mut engine).unwrap();
    let after=*engine.controls.last().unwrap();
    assert!(after>=before);
    engine.depth=0.0;engine.complete=false;
    runtime.advance(0.02,&mut engine).unwrap();
    assert!(*engine.controls.last().unwrap()>=after);
    assert!(engine.controls.windows(2).all(|w|(w[1]-w[0]).abs()<=0.10000001));
}
#[test]
fn hard_guard_remains_terminal() {
    let mut runtime=build(true,false).unwrap();
    start(&mut runtime);
    let mut engine=Engine::new();engine.depth=3.01;
    assert!(runtime.advance(0.01,&mut engine).is_err());
    assert_eq!(runtime.snapshot()["status"],"faulted");
    assert!(runtime.observation_feedback().is_err());
}
#[test]
fn legacy_closure_still_reaches_fixed_target_before_completion() {
    let mut runtime=build(false,false).unwrap();
    start(&mut runtime);
    let mut engine=Engine::new();engine.forces=[0.5;2];
    runtime.advance(0.1,&mut engine).unwrap();
    assert_eq!(runtime.snapshot()["status"],"running");
    assert!((*engine.controls.last().unwrap()-9.0).abs()<1e-9);
}
#[test]
fn unpinned_policy_is_rejected() {
    assert!(build(true,true).is_err());
}
#[test]
fn empty_grasp_times_out_without_claiming_success() {
    let mut runtime=build(true,false).unwrap();
    start(&mut runtime);
    let mut engine=Engine::new();
    for _ in 0..21 {runtime.advance(0.1,&mut engine).unwrap();}
    let snapshot=runtime.snapshot();
    assert_eq!(snapshot["status"],"waiting_for_action");
    assert_eq!(snapshot["requests"][0]["status"],"timed_out");
    assert_eq!(snapshot["requests"][0]["contact_control"]["last_sample_bilateral"],false);
}
