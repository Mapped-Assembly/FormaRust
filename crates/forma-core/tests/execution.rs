use forma_core::{
    execution::{Execution, Feedback, Physics},
    Error,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;
struct Engine {
    time: f64,
    force: f64,
    steps: usize,
}
impl Physics for Engine {
    fn step(&mut self, c: &BTreeMap<String, f64>) -> Result<Feedback, Error> {
        self.time += 0.01;
        self.steps += 1;
        Ok(feedback(self.time, c["axis"], self.force))
    }
}
fn feedback(time: f64, position: f64, force: f64) -> Feedback {
    Feedback {
        time_s: time,
        positions: BTreeMap::from([("axis".into(), position)]),
        observations: BTreeMap::from([("force".into(), force)]),
        fault: None,
        joints: vec![],
    }
}
fn inputs() -> (Value, Value, Value) {
    use sha2::{Digest, Sha256};
    let pin = format!("{:x}", Sha256::digest(b"{}"));
    let (mut p, mut t) = (
        json!({"format":"forma.machine-package","version":1,"definition":{"machine_id":"test","axes":[{"axis_id":"axis","minimum":0,"maximum":10,"neutral":0,"max_rate":10}]},"adapter":{"configuration_sha256":pin},"actions":[{"action_id":"grasp","handler":"move","parameters":{"target":{"minimum":0,"maximum":10}},"parameter_axes":{"target":"axis"},"targets":{},"rates":{"axis":10},"tool_parameters":[],"completion":{"source":"simulated","positions":true,"tolerance":0.01,"conditions":[{"observation":"force","operator":"gte","value":2}],"dwell_s":0.05,"timeout_s":0.5}}]}),
        json!({"format":"forma.native-runtime-task","version":1,"machine_id":"test","configuration_sha256":pin,"actions":[{"action_id":"grasp","parameters":{"target":1}}]}),
    );
    let c = json!({"format":"forma.mujoco-joints","version":1,"definition":p["definition"]});
    let pin = format!("{:x}", Sha256::digest(serde_json::to_vec(&c).unwrap()));
    p["adapter"]["configuration_sha256"] = json!(pin);
    t["configuration_sha256"] = json!(pin);
    (p, t, c)
}
#[test]
fn completion_requires_feedback_and_uninterrupted_dwell() {
    let (p, t, c) = inputs();
    let mut r = Execution::new(&p, &t, &c, 0.01, feedback(0.0, 0.0, 0.0)).unwrap();
    let mut e = Engine {
        time: 0.0,
        force: 0.0,
        steps: 0,
    };
    assert_eq!(r.runtime_revision(), None);
    assert_eq!(r.runtime_epoch(), None);
    r.start().unwrap();
    r.advance(0.1, &mut e).unwrap();
    assert_eq!(r.snapshot()["status"], "running");
    e.force = 3.0;
    r.advance(0.03, &mut e).unwrap();
    e.force = 0.0;
    r.advance(0.01, &mut e).unwrap();
    e.force = 3.0;
    r.advance(0.04, &mut e).unwrap();
    assert_eq!(r.snapshot()["status"], "running");
    r.advance(0.02, &mut e).unwrap();
    assert_eq!(r.snapshot()["status"], "completed");
    assert_eq!(r.snapshot()["receipts"].as_array().unwrap().len(), 1);
}
#[test]
fn pause_and_cancel_do_not_step_physics() {
    let (p, t, c) = inputs();
    let mut r = Execution::new(&p, &t, &c, 0.01, feedback(0.0, 0.0, 0.0)).unwrap();
    let mut e = Engine {
        time: 0.0,
        force: 0.0,
        steps: 0,
    };
    r.start().unwrap();
    r.advance(0.03, &mut e).unwrap();
    r.pause();
    r.advance(0.1, &mut e).unwrap();
    assert_eq!(e.steps, 3);
    assert_eq!(r.integrated_steps(), 3);
    r.start().unwrap();
    r.cancel();
    r.advance(0.1, &mut e).unwrap();
    assert_eq!(e.steps, 3);
    assert_eq!(r.integrated_steps(), 3);
    assert!(r.start().is_err());
}
#[test]
fn missing_force_times_out_without_success() {
    let (p, t, c) = inputs();
    let mut r = Execution::new(&p, &t, &c, 0.01, feedback(0.0, 0.0, 0.0)).unwrap();
    let mut e = Engine {
        time: 0.0,
        force: 0.0,
        steps: 0,
    };
    r.start().unwrap();
    for _ in 0..10 {
        if r.advance(0.1, &mut e).is_err() {
            break;
        }
    }
    assert_eq!(r.snapshot()["status"], "faulted");
    assert_eq!(r.snapshot()["receipts"], json!([]));
}
#[test]
fn reject_bad_pin_out_of_range_and_missing_observations() {
    let (p, mut t, c) = inputs();
    t["configuration_sha256"] = json!("b".repeat(64));
    assert!(Execution::new(&p, &t, &c, 0.01, feedback(0.0, 0.0, 0.0)).is_err());
    let (p, mut t, c) = inputs();
    t["actions"][0]["parameters"]["target"] = json!(11);
    assert!(Execution::new(&p, &t, &c, 0.01, feedback(0.0, 0.0, 0.0)).is_err());
    let (p, t, c) = inputs();
    let mut f = feedback(0.0, 0.0, 0.0);
    f.observations.clear();
    assert!(Execution::new(&p, &t, &c, 0.01, f).is_err());
}

#[test]
fn interactive_actions_preserve_clock_and_reject_stale_or_duplicate_requests() {
    use forma_core::execution::ActionRequest;
    let (p, _, c) = inputs();
    let mut runtime = Execution::interactive(
        &p,
        &c,
        0.01,
        feedback(0.0, 0.0, 3.0),
        "test-epoch".into(),
        ["axis".to_string()].into_iter().collect(),
        ["grasp".to_string()].into_iter().collect(),
    )
    .unwrap();
    let mut engine = Engine {
        time: 0.0,
        force: 3.0,
        steps: 0,
    };
    let request = |id: &str, revision, target| ActionRequest {
        request_id: id.into(),
        epoch: "test-epoch".into(),
        expected_revision: revision,
        action_id: "grasp".into(),
        parameters: BTreeMap::from([("target".into(), target)]),
    };
    let check_state = |runtime: &Execution| {
        let report = runtime.snapshot();
        assert_eq!(runtime.is_running(), report["status"] == "running");
        assert_eq!(runtime.status(), report["status"].as_str().unwrap());
        assert_eq!(runtime.runtime_epoch(), report["epoch"].as_str());
        assert_eq!(
            runtime.runtime_revision(),
            report["runtime_revision"].as_u64()
        );
        assert_eq!(
            runtime.time_s(),
            report["feedback"]["time_s"].as_f64().unwrap()
        );
        for receipt in report["requests"].as_array().unwrap() {
            let id = receipt["request_id"].as_str().unwrap();
            assert_eq!(runtime.request_receipt(id), Some(receipt));
        }
    };
    check_state(&runtime);
    assert_eq!(runtime.request_receipt("first"), None);
    let first = request("first", 0, 1.0);
    assert!(runtime.dispatch(request("invalid", 0, 11.0)).is_err());
    assert_eq!(engine.steps, 0);
    runtime.dispatch(first.clone()).unwrap();
    assert!(runtime.dispatch(request("busy", 1, 2.0)).is_err());
    for revision in [1, 3] {
        assert_eq!(runtime.live_tick().unwrap(), 0);
        runtime.pause();
        assert_eq!(runtime.snapshot()["tick"], 0);
        assert_eq!(runtime.runtime_revision(), Some(revision + 1));
        runtime.start().unwrap();
        assert_eq!(runtime.live_tick().unwrap(), 0);
        assert_eq!(runtime.runtime_revision(), Some(revision + 2));
    }
    runtime.advance_live(1, &mut engine).unwrap();
    assert_eq!(engine.steps, 1);
    assert_eq!(runtime.live_tick().unwrap(), 1);
    assert_eq!(runtime.snapshot()["tick"], 1);
    check_state(&runtime);
    while runtime.is_running() {
        runtime.advance(0.02, &mut engine).unwrap();
        check_state(&runtime);
    }
    assert_eq!(runtime.snapshot()["status"], "waiting_for_action");
    let time = engine.time;
    let steps = engine.steps;
    assert_eq!(
        runtime.dispatch(first.clone()).unwrap()["status"],
        "completed"
    );
    assert!(runtime.dispatch(request("stale", 0, 2.0)).is_err());
    assert!(runtime.dispatch(request("first", 0, 2.0)).is_err());
    runtime.advance(0.1, &mut engine).unwrap();
    assert_eq!(engine.steps, steps);
    let revision = runtime.snapshot()["runtime_revision"].as_u64().unwrap();
    runtime.dispatch(request("second", revision, 2.0)).unwrap();
    runtime.advance(0.01, &mut engine).unwrap();
    assert!(runtime.observation_feedback().unwrap().positions["axis"] > 1.0);
    while runtime.snapshot()["status"] == "running" {
        runtime.advance(0.1, &mut engine).unwrap();
    }
    assert!(engine.time > time);
    assert_eq!(runtime.snapshot()["receipts"].as_array().unwrap().len(), 2);
    runtime.cancel();
    assert_eq!(runtime.live_tick().unwrap(), engine.steps as u64);
    check_state(&runtime);
    let revision = runtime.snapshot()["runtime_revision"].as_u64().unwrap();
    assert!(runtime
        .dispatch(request("after-cancel", revision, 3.0))
        .is_err());
}

fn constrained(limits: Value, initial: Feedback) -> Result<Execution, Error> {
    use sha2::{Digest, Sha256};
    let (mut p, mut t, mut config) = inputs();
    config["motion_limits"] = limits;
    let pin = format!("{:x}", Sha256::digest(serde_json::to_vec(&config).unwrap()));
    p["adapter"]["configuration_sha256"] = json!(pin);
    t["configuration_sha256"] = json!(pin);
    Execution::new(&p, &t, &config, 0.01, initial)
}

fn motion_limits() -> Value {
    json!({"enforce_axis_bounds":true,"projections":[{"body":"slide","reference":"base",
        "direction":[0.6,0.8,0.0],"minimum_mm":4.9,"maximum_mm":5.1}]})
}

fn measured(tick: usize) -> Feedback {
    let mut f = feedback(tick as f64 * 0.01, tick as f64 * 0.1, 3.);
    for (body, x, y) in [("slide", 7., 5.), ("base", 4., 1.)] {
        f.observations.insert(format!("body:{body}:x_mm"), x);
        f.observations.insert(format!("body:{body}:y_mm"), y);
    }
    f
}

#[test]
fn bad_motion_limits_or_missing_reference_fail_before_stepping() {
    let mut invalid = motion_limits();
    invalid["projections"][0]["direction"] = json!([1., 2., 3.]);
    assert!(constrained(invalid, measured(0)).is_err());
    let mut initial = measured(0);
    initial.observations.remove("body:base:y_mm");
    assert!(constrained(motion_limits(), initial).is_err());
}

#[test]
fn a_single_bad_tick_rejects_the_entire_move_and_keeps_last_good_feedback() {
    struct Spike(usize, &'static str);
    impl Physics for Spike {
        fn step(&mut self, _: &BTreeMap<String, f64>) -> Result<Feedback, Error> {
            self.0 += 1;
            let mut f = measured(self.0);
            if self.0 == 4 {
                match self.1 {
                    "axis" => *f.positions.get_mut("axis").unwrap() = 10.1,
                    "above" => *f.observations.get_mut("body:slide:y_mm").unwrap() += 1.,
                    "below" => *f.observations.get_mut("body:base:x_mm").unwrap() += 1.,
                    _ => {
                        f.observations.remove("body:base:x_mm");
                    }
                }
            }
            Ok(f)
        }
    }
    for mode in ["axis", "above", "below", "missing"] {
        let mut run = constrained(motion_limits(), measured(0)).unwrap();
        let mut physics = Spike(0, mode);
        run.start().unwrap();
        assert!(run.advance(0.1, &mut physics).is_err());
        assert_eq!(physics.0, 4);
        assert_eq!(run.integrated_steps(), 3);
        let report = run.snapshot();
        assert_eq!(report["status"], "faulted");
        assert_eq!(report["receipts"], json!([]));
        assert_eq!(report["feedback"]["time_s"], 0.03);
        assert_eq!(report["fault_diagnostic"]["sample_time_s"], 0.04);
        assert_eq!(report["fault_diagnostic"]["feedback_valid"], false);
        assert!(run.start().is_err());
    }
}

#[test]
fn preview_starts_with_current_state_and_an_independent_request_budget() {
    use forma_core::execution::ActionRequest;
    let (p, _, c) = inputs();
    let mut live = Execution::interactive(
        &p,
        &c,
        0.01,
        feedback(0., 0., 3.),
        "live".into(),
        ["axis".to_owned()].into_iter().collect(),
        ["grasp".to_owned()].into_iter().collect(),
    )
    .unwrap();
    let mut physics = Engine {
        time: 0.,
        force: 3.,
        steps: 0,
    };
    let request = |id: usize, revision: u64| ActionRequest {
        request_id: format!("grasp-{id}"),
        epoch: "live".into(),
        expected_revision: revision,
        action_id: "grasp".into(),
        parameters: BTreeMap::from([("target".into(), 1.)]),
    };
    for prior in 0..=255 {
        let revision = live.runtime_revision().unwrap();
        if [0, 100, 255].contains(&prior) {
            let before = live.snapshot();
            assert_eq!(before["receipts"].as_array().unwrap().len(), prior);
            let mut preview = live.fork_preview().unwrap();
            assert_eq!(preview.integrated_steps(), physics.steps as u64);
            let mut expected = before.clone();
            expected["receipts"] = json!([]);
            expected["requests"] = json!([]);
            assert_eq!(preview.snapshot(), expected);
            // Reuse an ID from live history without consuming a live slot.
            preview.dispatch(request(0, revision)).unwrap();
            assert!(preview.fork_preview().is_err());
            preview.cancel();
            assert_eq!(live.snapshot(), before);
            assert_eq!(live.clone().snapshot(), before);
        }
        live.dispatch(request(prior, revision)).unwrap();
        while live.is_running() {
            live.advance(0.02, &mut physics).unwrap();
        }
    }
    assert_eq!(live.snapshot()["receipts"].as_array().unwrap().len(), 256);
}
