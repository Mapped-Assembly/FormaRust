//! Public API regression test for the single-carton project. Only the feedback
//! stream is synthetic. The installed project inputs and controller are unchanged.
use forma_core::{
    execution::{
        instance::{AgentCommand, Position},
        live::{self, Cursor, Files},
        Execution, Feedback, Physics,
    },
    observation::ObservationRequest,
    Error,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const DT: f64 = 0.002;

const PUSH: &str = r#"body_contact:["carton","link-west"]"#;
const BODY: &str = "body_contact_pairs_complete";
const GEOM: &str = "contact_pairs_complete";

/// Change one observation on one tick. None removes the key entirely.
type Edit = (u64, &'static str, Option<f64>);

struct Probe<'a> {
    tick: u64,
    edits: &'a [Edit],
}

impl Probe<'_> {
    fn frame(&self, west: f64) -> Feedback {
        let force = if self.tick == 175 { 1. } else { 0. };
        let carton = -865. + (west - 35.).clamp(0., 115.);
        let mut observations = BTreeMap::from([
            (GEOM.into(), 1.),
            (BODY.into(), 1.),
            (PUSH.into(), force),
            (r#"body_contact:["bed","carton"]"#.into(), 0.49),
            (
                "body:carton:linear_speed_m_s".into(),
                if (35.0..150.0).contains(&west) {
                    0.1
                } else {
                    0.
                },
            ),
            ("body:carton:angular_speed_rad_s".into(), 0.),
            ("max_penetration_mm".into(), 0.),
        ]);
        for (name, coords) in [
            ("link-west", [-1000. + west, 0., 0.]),
            ("link-east", [-1000., 150., 0.]),
            ("carton", [carton, 0., 0.]),
            ("bed", [-850., 0., -35.]),
        ] {
            for (axis, value) in ["x", "y", "z"].into_iter().zip(coords) {
                observations.insert(format!("body:{name}:{axis}_mm"), value);
            }
        }
        for &(tick, key, value) in self.edits {
            if tick == self.tick {
                match value {
                    Some(n) => {
                        observations.insert(key.into(), n);
                    }
                    None => {
                        observations.remove(key);
                    }
                }
            }
        }
        Feedback {
            time_s: self.tick as f64 * DT,
            positions: BTreeMap::from([("axis-west".into(), west), ("axis-east".into(), 0.)]),
            observations,
            joints: vec![],
            fault: None,
        }
    }
}

impl Physics for Probe<'_> {
    fn step(&mut self, controls: &BTreeMap<String, f64>) -> Result<Feedback, Error> {
        self.tick += 1;
        Ok(self.frame(controls["axis-west"]))
    }
}

fn open(files: &Files, probe: &Probe) -> Execution {
    let package: Value = serde_json::from_slice(&files["machine-package.json"]).unwrap();
    let config: Value = serde_json::from_slice(&files["configuration.json"]).unwrap();
    let request: ObservationRequest = serde_json::from_slice(&files["observation.json"]).unwrap();
    Execution::for_observation(&package, &config, DT, probe.frame(0.), &request).unwrap()
}

/// Rebuild the controller and inventory from the recorded command and fresh samples.
fn restore(run: &Execution, files: &Files, probe: &mut Probe) -> Execution {
    let bytes = run
        .save_live(files.clone(), vec![probe.tick as f64 * DT], vec![])
        .unwrap();
    let (inputs, cursor) = Cursor::read(&bytes).unwrap();
    probe.tick = 0;
    let mut fresh = open(&inputs, probe);
    fresh.reconstruct_live(&cursor, probe).unwrap();
    assert_eq!(probe.tick, cursor.tick());
    fresh
}

fn check(edits: &[Edit], driven: bool, delivered: bool) {
    let files = live::read_inputs(|name| {
        Ok(match name {
            "machine-package.json" => {
                &include_bytes!("../../../fixtures/projects126/yard/machine-package.json")[..]
            }
            "configuration.json" => {
                include_bytes!("../../../fixtures/projects126/yard/configuration.json")
            }
            "observation.json" => {
                include_bytes!("../../../fixtures/projects126/yard/observation.json")
            }
            "model.xml" => include_bytes!("../../../fixtures/projects126/yard/model.xml"),
            _ => panic!("unexpected input {name}"),
        }
        .to_vec())
    })
    .unwrap();
    let mut probe = Probe { tick: 0, edits };
    let mut run = open(&files, &probe);
    let attached = run
        .agent_command(AgentCommand::Attach {
            instance_id: "west".into(),
            nonce: "probe".into(),
            revision: 0,
        })
        .unwrap();
    run.agent_command(AgentCommand::Goal {
        session_id: attached["session_id"].as_str().unwrap().into(),
        revision: 0,
        position: Position::Scalar(150.),
    })
    .unwrap();
    run.advance_live(2000, &mut probe).unwrap();
    assert_eq!(run.status(), "waiting_for_action");
    let before = run.live_inventory(r#""inspect""#).unwrap();
    let decision = json!({"reconcile":{
        "operation":"html-confirm","owner":"west","transfer":"pull-1",
        "expected_revision":before["state"]["revision"],"tick":run.live_tick().unwrap()
    }});
    assert_eq!(probe.tick, 800);
    assert_eq!(before["state"]["transfer"]["driver_contact"], driven);
    let mut run = restore(&run, &files, &mut probe);
    let request = decision.to_string();
    let reply = run.live_inventory(&request).unwrap();
    if delivered {
        assert_eq!(reply["ok"], true);
    } else {
        assert_eq!(reply["error"]["code"], "UNCONFIRMED");
    }
    let mut resumed = restore(&run, &files, &mut probe);
    assert_eq!(resumed.live_inventory(&request).unwrap(), reply);
    let after = resumed.live_inventory(r#""inspect""#).unwrap();
    let state = &after["state"];
    let events = state["history"]["events"].as_array().unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|e| e["action"]["kind"] == "dispatch")
            .count(),
        usize::from(delivered)
    );
    assert_eq!(
        state["reservations"].as_object().unwrap().len(),
        usize::from(!delivered)
    );
}

#[test]
fn complete_push_dispatches_once() {
    check(&[], true, true);
}

#[test]
fn zero_or_omitted_push_preserves_stock() {
    check(&[(175, PUSH, Some(0.))], false, false);
    check(&[(175, PUSH, None)], false, false);
}

#[test]
fn partial_push_preserves_stock() {
    check(
        &[
            (175, BODY, Some(0.)),
            (175, GEOM, Some(0.)),
            (175, r#"contact:["unknown","wall"]"#, Some(1.)),
        ],
        false,
        false,
    );
    for flag in [BODY, GEOM] {
        check(&[(175, flag, Some(0.))], false, false);
    }
}

#[test]
fn missing_flags_or_participants_cannot_establish_push() {
    for key in [BODY, GEOM, "body:link-west:x_mm", "body:carton:x_mm"] {
        check(&[(175, key, None)], false, false);
    }
}

#[test]
fn later_complete_push_recovers_but_partial_settling_does_not() {
    check(&[(175, BODY, None), (176, PUSH, Some(1.))], true, true);
    check(&[(795, BODY, None)], true, false);
}
