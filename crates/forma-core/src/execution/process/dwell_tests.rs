//! Drive the installed mill scheduler with deterministic synthetic readings.
use super::*;
use crate::execution::{
    live::{self, Cursor, Files},
    sequence::Sequence,
    Physics,
};

const DT: f64 = 0.003;

fn inputs() -> Files {
    macro_rules! mill {
        ($name:literal) => {
            include_bytes!(concat!("../../../../../fixtures/projects126/mill/", $name)).to_vec()
        };
    }
    live::read_inputs(|name| {
        Ok(match name {
            "machine-package.json" => mill!("machine-package.json"),
            "configuration.json" => mill!("configuration.json"),
            "observation.json" => mill!("observation.json"),
            "model.xml" => mill!("model.xml"),
            _ => panic!("unexpected mill input"),
        })
    })
    .unwrap()
}

fn open(files: &Files) -> Execution {
    let config: Value = serde_json::from_slice(&files["configuration.json"]).unwrap();
    let positions = config["bindings"]
        .as_object()
        .unwrap()
        .keys()
        .map(|k| (k.clone(), 0.))
        .collect();
    Execution::for_observation(
        &serde_json::from_slice(&files["machine-package.json"]).unwrap(),
        &config,
        DT,
        frame(0, &positions, false),
        &serde_json::from_slice(&files["observation.json"]).unwrap(),
    )
    .unwrap()
}

fn frame(tick: u64, positions: &Map, supported: bool) -> Feedback {
    let mut observations = Map::from([
        ("contact_pairs_complete".into(), 1.),
        ("body_contact_pairs_complete".into(), 1.),
        ("max_penetration_mm".into(), 0.),
        ("body:skid:linear_speed_m_s".into(), 0.),
        (
            "body:roll:angle_rad".into(),
            -positions["axis-feed"].to_radians() * 79.57747154594767 / 120.,
        ),
        (r#"body_contact:["feed","roll"]"#.into(), 50.),
        (
            r#"body_contact:["bed","skid"]"#.into(),
            if supported { 50. } else { 0. },
        ),
    ]);
    for body in positions
        .keys()
        .map(|k| k.strip_prefix("axis-").unwrap())
        .chain(["bed", "mount", "roll", "skid"])
    {
        for axis in ["x", "y", "z"] {
            observations.insert(format!("body:{body}:{axis}_mm"), 0.);
        }
    }
    Feedback {
        time_s: tick as f64 * DT,
        positions: positions.clone(),
        observations,
        fault: None,
        joints: vec![],
    }
}

struct Probe {
    tick: u64,
    first_support: u64,
    gap: Option<u64>,
}

impl Physics for Probe {
    fn step(&mut self, controls: &Map) -> Result<Feedback, Error> {
        self.tick += 1;
        Ok(frame(
            self.tick,
            controls,
            self.tick >= self.first_support && Some(self.tick) != self.gap,
        ))
    }
}

fn weave(first_support: u64, gap: Option<u64>, resume: Option<u64>) -> Value {
    let files = inputs();
    let mut run = open(&files);
    let mut probe = Probe {
        tick: 0,
        first_support,
        gap,
    };
    run.continue_sequence().unwrap();
    if let Some(tick) = resume {
        run.advance_live(tick, &mut probe).unwrap();
        let saved = run
            .save_live(files.clone(), vec![tick as f64 * DT], vec![])
            .unwrap();
        let (files, cursor) = Cursor::read(&saved).unwrap();
        run = open(&files);
        probe.tick = 0;
        run.reconstruct_live(&cursor, &mut probe).unwrap();
        assert_eq!(probe.tick, tick);
    }
    run.advance_live(1300 - probe.tick, &mut probe).unwrap();
    let result = run.live_inventory(r#""inspect""#).unwrap();
    let row = &result["state"]["process"]["trace"][1];
    assert_eq!(row["phase"], "weave", "{result}");
    assert_eq!(row["motion"], "completed");
    row.clone()
}

#[test]
fn late_support_at_completed_weave_boundary() {
    let end = weave(1, None, None)["tick"].as_u64().unwrap();
    let short = weave(end - 33, None, None);
    assert_eq!(short["settled_ticks"], 34);
    assert_eq!(short["verified"], false);
    assert_eq!(short["settled_first_tick"], end - 33);
    let enough = weave(end - 34, None, None);
    assert_eq!(enough["settled_ticks"], 35);
    assert_eq!(enough["verified"], true);
    assert_eq!(enough["settled_first_tick"], end - 34);
    assert_eq!(weave(end - 34, None, Some(end - 1)), enough);
    assert_eq!(weave(1, Some(end - 34), Some(end - 1)), short);
}

#[test]
fn jam_at_timeout_requires_the_same_span() {
    for count in [34, 35] {
        let run = open(&inputs());
        let mut f = run.feedback.clone();
        let Some(Sequence::Process(mut p)) = run.interactive.unwrap().sequence else {
            panic!()
        };
        p.stage = p.steps.iter().position(|s| s.phase == Push).unwrap();
        for key in [&p.sensors.push, &p.sensors.gate] {
            f.observations.insert(key.key().to_owned(), 50.);
        }
        for tick in 1..=count {
            p.sample(&f, tick, (tick == count).then_some(false))
                .unwrap();
        }
        assert_eq!(p.retry, count == 35);
        assert_eq!(
            p.trace[0]["cause"],
            if count == 35 {
                "GATE_JAM"
            } else {
                "MOTION_TIMEOUT"
            }
        );
    }
}

#[test]
fn legacy_replay_still_checks_the_decision() {
    let mut run = open(&inputs());
    run.continue_sequence().unwrap();
    let mut probe = Probe {
        tick: 0,
        first_support: 1,
        gap: None,
    };
    run.advance_live(300, &mut probe).unwrap();
    let sequence = run.interactive.unwrap().sequence.unwrap();
    let mut state = sequence.snapshot();
    let row = state["process"]["trace"][0].as_object_mut().unwrap();
    row.remove("settled_first_tick");
    assert!(sequence.verify(&state, true, false).is_err());
    state["process"]["trace"][0]
        .as_object_mut()
        .unwrap()
        .remove("jam_first_tick");
    sequence.verify(&state, true, false).unwrap();
    state["process"]["trace"][0]["verified"] = json!(false);
    assert!(sequence.verify(&state, true, false).is_err());
}

#[test]
fn missing_gate_is_unknown_even_with_explicit_zero() {
    for explicit in [false, true] {
        let run = open(&inputs());
        let mut f = run.feedback.clone();
        let Some(Sequence::Process(mut p)) = run.interactive.unwrap().sequence else {
            panic!()
        };
        p.stage = p.steps.iter().position(|s| s.phase == Push).unwrap();
        f.observations
            .insert("body:skid:x_mm".into(), p.equipment.load_x_mm);
        f.observations
            .insert(r#"body_contact:["pusher","skid"]"#.into(), 50.);
        f.observations
            .insert(r#"body_contact:["pallet","skid"]"#.into(), 50.);
        for tick in 1..=34 {
            p.sample(&f, tick, None).unwrap();
        }
        assert_eq!(p.settled.samples, 34);
        assert!(f.observations.remove("body:gate:x_mm").is_some());
        if explicit {
            f.observations
                .insert(r#"body_contact:["gate","skid"]"#.into(), 0.);
        }
        assert!(p.sample(&f, 35, Some(true)).is_err());
        assert!(p.trace.is_empty());
    }
}

#[test]
fn mill_claims_are_exclusive_and_replayed_from_the_pinned_owner() {
    let run = open(&inputs());
    let sequence = run.interactive.unwrap().sequence.unwrap();
    let mut state = sequence.snapshot();
    let ledger = &mut state["process"]["ledger"];
    assert_eq!(
        ledger["claims"]["yarn"],
        json!({"kind":"exclusive_input","owner":"mill","lot":"yarn"})
    );
    assert_eq!(ledger["claims"].as_object().unwrap().len(), 6);
    sequence.verify(&state, true, false).unwrap();
    let mut forged = state.clone();
    forged["process"]["ledger"]["claims"]["yarn"]["owner"] = json!("other");
    assert!(sequence.verify(&forged, true, false).is_err());
    state["process"]["ledger"]
        .as_object_mut()
        .unwrap()
        .remove("claims");
    sequence.verify(&state, true, false).unwrap();
    state["process"]["ledger"]["reservations"] = json!([]);
    assert!(sequence.verify(&state, true, false).is_err());
}
