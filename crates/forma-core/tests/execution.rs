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
    r.start().unwrap();
    r.cancel();
    r.advance(0.1, &mut e).unwrap();
    assert_eq!(e.steps, 3);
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
