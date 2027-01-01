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
            ("contact_pairs_complete".into(), 1.0),
            ("penetration_pair_mm:[\"jaw\",\"payload\"]".into(), depth),
            ("contact:[\"jaw\",\"payload\"]".into(), 12.0),
        ]),
        fault: None,
        joints: vec![],
    }
}

fn runtime() -> Execution {
    runtime_at(0.01)
}

fn runtime_at(dt: f64) -> Execution {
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
        &package,
        &config,
        dt,
        feedback(0.0, 0.0),
        "epoch".into(),
        BTreeSet::from(["axis".into()]),
        BTreeSet::from(["move".into()]),
    )
    .unwrap()
}

struct OneSample(Feedback, usize);
impl Physics for OneSample {
    fn step(&mut self, _: &BTreeMap<String, f64>) -> Result<Feedback, Error> {
        self.1 += 1;
        Ok(self.0.clone())
    }
}

fn dispatch(runtime: &mut Execution) -> Value {
    runtime
        .dispatch(ActionRequest {
            request_id: "request".into(),
            epoch: "epoch".into(),
            expected_revision: 0,
            action_id: "move".into(),
            parameters: BTreeMap::new(),
        })
        .unwrap()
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
    assert_eq!(
        diagnostic["penetration"]["violating_pairs"][0]["geometry_pair"],
        json!(["jaw", "payload"])
    );
    assert_eq!(
        diagnostic["penetration"]["violating_pairs"][0]["normal_force_n"],
        12.0
    );
    assert_eq!(snapshot["requests"][0]["fault_diagnostic"], *diagnostic);
    assert_eq!(snapshot["feedback"]["time_s"], 0.0);
    let scoped = runtime
        .scoped_fault_diagnostic(&BTreeSet::from(["jaw".into()]))
        .unwrap();
    assert_eq!(scoped["penetration"]["violating_pairs"], json!([]));
    assert_eq!(scoped["penetration"]["withheld_pair_count"], 1);
    assert_terminal(&mut runtime, &mut engine);
}

fn assert_terminal(runtime: &mut Execution, engine: &mut OneSample) {
    let snapshot = runtime.snapshot();
    assert_eq!(snapshot["status"], "faulted");
    assert_eq!(runtime.live_tick().unwrap(), 0);
    assert_eq!(snapshot["tick"], 0);
    assert_eq!(snapshot["feedback_valid"], false);
    assert!(runtime.observation_feedback().is_err());
    assert!(runtime.start().is_err());
    assert!(runtime.wait(0.01, engine).is_err());
    runtime.advance(0.01, engine).unwrap();
    runtime.advance_live(1, engine).unwrap();
    assert_eq!(engine.1, 1);
    assert_eq!(runtime.snapshot(), snapshot);
}

#[test]
fn live_and_timed_ticks_publish_identical_faults_and_accept_the_limit() {
    for depth in [3.0, 3.25] {
        let mut timed = runtime();
        let mut live = runtime();
        dispatch(&mut timed);
        dispatch(&mut live);
        let mut clock = OneSample(feedback(0.01, depth), 0);
        let mut steps = OneSample(clock.0.clone(), 0);
        let expected_fault = depth > 3.0;
        assert_eq!(timed.advance(0.01, &mut clock).is_err(), expected_fault);
        assert_eq!(live.advance_live(1, &mut steps).is_err(), expected_fault);
        assert_eq!(live.snapshot(), timed.snapshot());
        if expected_fault {
            let receipt = live.request_receipt("request").unwrap();
            assert_eq!(receipt["status"], "faulted");
            assert_eq!(receipt["feedback_valid"], false);
            assert_eq!(
                receipt["fault_diagnostic"],
                *live.fault_diagnostic().unwrap()
            );
            assert_eq!(live.time_s(), 0.0);
            assert_terminal(&mut live, &mut steps);
        } else {
            assert_eq!(live.observation_feedback().unwrap().time_s, 0.01);
            assert!(live.fault_diagnostic().is_none());
        }
    }
}

#[test]
fn live_action_timeout_retains_valid_feedback_and_allows_recovery() {
    let mut runtime = runtime();
    dispatch(&mut runtime);
    // The measured axis stays at zero throughout the one-second move budget.
    for tick in 1..=100 {
        let mut engine = OneSample(feedback(f64::from(tick) * 0.01, 0.0), 0);
        runtime.advance_live(1, &mut engine).unwrap();
    }
    let receipt = runtime.request_receipt("request").unwrap();
    assert_eq!(receipt["status"], "timed_out");
    assert_eq!(receipt["feedback_valid"], true);
    assert_eq!(runtime.status(), "waiting_for_action");
    assert!(runtime.fault_diagnostic().is_none());
    runtime
        .wait(0.01, &mut OneSample(feedback(1.01, 0.0), 0))
        .unwrap();
    assert_eq!(runtime.observation_feedback().unwrap().time_s, 1.01);
    assert_eq!(runtime.live_tick().unwrap(), 101);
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
    assert_eq!(runtime.time_s(), 0.0);
    assert_terminal(&mut runtime, &mut engine);
}

#[test]
fn a_rejected_second_sample_preserves_the_accepted_clock() {
    for rejected in [feedback(0.02, 3.25), feedback(0.03, 0.)] {
        let mut run = runtime();
        dispatch(&mut run);
        let mut engine = OneSample(feedback(0.01, 3.), 0);
        run.advance_live(1, &mut engine).unwrap();
        run.advance(0.005, &mut engine).unwrap();
        run.pause();
        run.pause();
        run.advance(0.1, &mut engine).unwrap();
        run.start().unwrap();
        assert_eq!(engine.1, 1);
        assert_eq!(run.runtime_revision(), Some(4));
        engine.0 = rejected;
        assert!(run.advance(0.005, &mut engine).is_err());
        assert_eq!(run.runtime_revision(), Some(5));
        run.advance_live(1, &mut engine).unwrap();
        assert_eq!(engine.1, 2);
        assert_eq!(run.integrated_steps(), 1);
        assert_eq!(run.live_tick().unwrap(), 1);
        assert_eq!(run.snapshot()["tick"], 1);
        assert_eq!(run.time_s(), 0.01);
    }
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

#[test]
fn body_authorization_and_missing_force_do_not_invent_identities_or_zeroes() {
    let mut runtime = runtime();
    let mut sample = feedback(0.01, 3.25);
    sample.observations.remove("contact_pairs_complete");
    let mut engine = OneSample(sample, 0);
    assert!(runtime.wait(0.01, &mut engine).is_err());
    let geoms = BTreeSet::from(["jaw".into(), "payload".into()]);
    let mapping = BTreeMap::from([
        ("jaw".into(), "hidden-jaw-body".into()),
        ("payload".into(), "native-object".into()),
    ]);
    let bodies = BTreeMap::from([("authorized-object".into(), "native-object".into())]);
    let diagnostic = runtime
        .scoped_fault_diagnostic_with_bodies(&geoms, &bodies, &mapping)
        .unwrap();
    assert_eq!(
        diagnostic["penetration"]["violating_pairs"][0]["scoped_body_pair"],
        json!([null, "authorized-object"])
    );
    assert!(diagnostic["penetration"]["violating_pairs"][0]["normal_force_n"].is_null());
    assert!(!diagnostic.to_string().contains("hidden-jaw-body"));
    let partial = runtime
        .scoped_fault_diagnostic_with_bodies(&BTreeSet::from(["payload".into()]), &bodies, &mapping)
        .unwrap();
    assert_eq!(partial["penetration"]["violating_pairs"], json!([]));
    runtime.cancel();
    runtime.pause();
    assert_eq!(runtime.snapshot()["status"], "faulted");
    assert!(runtime.observation_feedback().is_err());
    assert!(runtime.start().is_err());
    assert_eq!(
        runtime
            .scoped_fault_diagnostic_with_bodies(&geoms, &bodies, &mapping)
            .unwrap(),
        diagnostic
    );
}

#[test]
fn missing_maximum_and_clock_errors_keep_last_valid_feedback() {
    let mut runtime = runtime();
    let mut sample = feedback(0.01, 0.0);
    sample.observations.clear();
    assert!(runtime.wait(0.01, &mut OneSample(sample, 0)).is_err());
    let diagnostic = runtime.fault_diagnostic().unwrap();
    assert!(diagnostic["penetration"]["measured_max_mm"].is_null());
    assert_eq!(diagnostic["penetration"]["pair_telemetry_complete"], false);
    assert_eq!(runtime.snapshot()["feedback"]["time_s"], 0.0);
    let mut runtime = self::runtime();
    assert!(runtime
        .wait(0.01, &mut OneSample(feedback(0.02, 0.0), 0))
        .is_err());
    assert_eq!(runtime.fault_diagnostic().unwrap()["code"], "physics_clock");
    assert_eq!(runtime.snapshot()["feedback"]["time_s"], 0.0);
}

#[test]
fn bounded_pair_diagnostics_report_truncation() {
    let mut runtime = runtime();
    let mut sample = feedback(0.01, 10.0);
    sample
        .observations
        .remove("penetration_pair_mm:[\"jaw\",\"payload\"]");
    for i in 0..40 {
        sample.observations.insert(
            format!("penetration_pair_mm:[\"a{i:02}\",\"b\"]"),
            4.0 + f64::from(i) * 0.1,
        );
    }
    assert!(runtime.wait(0.01, &mut OneSample(sample, 0)).is_err());
    let penetration = &runtime.fault_diagnostic().unwrap()["penetration"];
    assert_eq!(penetration["known_violating_pair_count"], 40);
    assert_eq!(penetration["violating_pairs"].as_array().unwrap().len(), 32);
    assert_eq!(penetration["truncated"], true);
    assert!(penetration["violating_pairs"][0]["normal_force_n"].is_null());
}

#[test]
fn wait_rounding_and_read_only_observation_errors_do_not_change_the_schedule() {
    struct Clock {
        dt: f64,
        time: f64,
        calls: u64,
    }
    impl Physics for Clock {
        fn step(&mut self, _: &BTreeMap<String, f64>) -> Result<Feedback, Error> {
            self.calls += 1;
            self.time += self.dt;
            Ok(feedback(self.time, 0.0))
        }
    }
    for (dt, ticks) in [(0.002, 1000), (0.003, 666)] {
        let mut run = runtime_at(dt);
        assert_eq!(run.wait_duration_ticks(dt / 2.0).unwrap(), 1);
        assert_eq!(run.wait_duration_ticks(6.0 * dt).unwrap(), 6);
        assert_eq!(run.wait_duration_ticks(2.0).unwrap(), ticks);
        for invalid in [0.0, -dt, f64::NAN, f64::INFINITY, 2.0 + dt] {
            assert!(run.wait_duration_ticks(invalid).is_err());
        }
        let mut engine = Clock {
            dt,
            time: 0.0,
            calls: 0,
        };
        let start = run.snapshot();
        assert!(run.wait_ticks(ticks + 1, &mut engine).is_err());
        assert_eq!(run.snapshot(), start);
        assert_eq!(engine.calls, 0);
        let results = run
            .wait_recorded(2.0, &mut engine, |_| Err::<(), _>("projection failed"))
            .unwrap();
        assert_eq!(results.len(), 100);
        assert!(results.iter().all(Result::is_err));
        assert_eq!(engine.calls, ticks);
        assert_eq!(run.live_tick().unwrap(), ticks);
    }
    assert!(runtime_at(0.000001).wait_duration_ticks(2.0).is_err());
}
