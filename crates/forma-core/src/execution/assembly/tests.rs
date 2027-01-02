//! Exercise single-tick defects independently of the installed MuJoCo trials.
use super::*;
use crate::observation::ObservationRequest;

fn configuration() -> Value {
    serde_json::from_str(include_str!(
        "../../../../../fixtures/projects126/microquad/configuration.json"
    ))
    .unwrap()
}

#[test]
fn preflight_rejects_unavailable_supports_extra_motion_and_duplicated_stock() {
    let p: Plan = serde_json::from_value(configuration()["live_assembly"].clone()).unwrap();
    let neutral = &p.steps[0].position;
    p.inventory().unwrap();
    p.validate(neutral, 0.1).unwrap();
    let mut edit = p.clone();
    edit.seats[0].support = edit.joints[0].part.clone();
    assert!(edit.validate(neutral, 0.1).is_err());
    let mut edit = p.clone();
    let index = p.steps.iter().position(|s| s.phase == Insert).unwrap();
    edit.steps[index].position.insert(p.lift_axis.clone(), 1.);
    assert!(edit.validate(neutral, 0.1).is_err());
    let mut edit = p.clone();
    edit.steps[index].position.remove(&p.unlock_axis);
    assert!(edit.validate(neutral, 0.1).is_err());
    let mut edit = p.clone();
    edit.kit[1].body = edit.kit[0].body.clone();
    assert!(edit.inventory().is_err());
}

fn pose(f: &mut Feedback, name: &str, xyz: [f64; 3]) {
    for (axis, value) in ["x", "y", "z"].into_iter().zip(xyz) {
        f.observations
            .insert(format!("body:{name}:{axis}_mm"), value);
    }
    f.observations
        .insert(format!("body:{name}:linear_speed_m_s"), 0.);
}

// Bind the same plan with a synthetic observation channel. Jump the observer
// alone to the proof stage so a one-sample interruption is easy to isolate.
fn proof() -> (Box<Assembly>, Feedback) {
    let config = configuration();
    let package: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/projects126/microquad/machine-package.json"
    ))
    .unwrap();
    let request: ObservationRequest = serde_json::from_str(include_str!(
        "../../../../../fixtures/projects126/microquad/observation.json"
    ))
    .unwrap();
    let p: Plan = serde_json::from_value(config["live_assembly"].clone()).unwrap();
    let mut f = Feedback {
        time_s: 0.,
        positions: p.steps[0].position.clone(),
        observations: Map::from([
            ("contact_pairs_complete".into(), 1.),
            ("body_contact_pairs_complete".into(), 1.),
            ("max_penetration_mm".into(), 0.),
        ]),
        fault: None,
        joints: vec![],
    };
    for key in f.positions.clone().keys() {
        pose(&mut f, key.strip_prefix("axis-").unwrap(), [0.; 3]);
    }
    pose(&mut f, "mount", [0.; 3]);
    pose(&mut f, &p.frame, [0.; 3]);
    pose(&mut f, &p.bed, [0.; 3]);
    for j in &p.joints {
        pose(&mut f, &j.latch, [0.; 3]);
        pose(&mut f, &j.part, [66. * f64::from(j.side), 0., 0.]);
    }
    for s in &p.seats {
        pose(&mut f, &s.part, [0., 0., 45.]);
    }
    let run = Execution::for_observation(&package, &config, 0.002, f.clone(), &request).unwrap();
    let Some(Sequence::Assembly(mut a)) = run.interactive.unwrap().sequence else {
        panic!()
    };
    a.stage = p.steps.iter().position(|s| s.phase == Proof).unwrap();
    pose(&mut f, &p.frame, [0., 0., 32.]);
    for (j, k) in p.joints.iter().zip(&a.drivers) {
        let [x, y, z] = j.seat_mm;
        pose(&mut f, &j.part, [x, y, z + 32.]);
        for key in [&k.latch, &k.frame, &k.pad] {
            f.observations.insert(key.key().to_owned(), 0.08);
        }
    }
    for (s, k) in p.seats.iter().zip(&a.gates) {
        let [x, y, z] = s.seat_mm;
        pose(&mut f, &s.part, [x, y, z + 32.]);
        f.observations.insert(k.support.key().to_owned(), 0.01);
    }
    (a, f)
}

#[test]
fn proof_needs_consecutive_load_on_every_shoe_and_cannot_consume_stock() {
    let (mut a, mut f) = proof();
    for tick in 1..=49 {
        a.sample(&f, tick, None).unwrap();
    }
    assert_eq!(a.measurements.proof_ticks, 49);
    let shoe = a.drivers[0].pad.key().to_owned();
    f.observations.remove(&shoe);
    a.sample(&f, 50, None).unwrap();
    assert_eq!(a.measurements.proof_ticks, 0);
    f.observations.insert(shoe, 0.08);
    for tick in 51..=99 {
        a.sample(&f, tick, None).unwrap();
    }
    let mut short = a.clone();
    short.sample(&f, 100, Some(true)).unwrap();
    assert_eq!(short.status, "blocked");
    let snapshot = short.snapshot();
    assert_eq!(snapshot["claims"].as_object().unwrap().len(), 18);
    for part in &short.plan.kit {
        assert_eq!(
            snapshot["claims"][&part.id],
            json!({"kind":"exclusive_input","owner":"microquad","lot":part.id})
        );
    }
    a.sample(&f, 100, None).unwrap();
    a.sample(&f, 101, Some(true)).unwrap();
    assert_eq!(a.snapshot()["phase"], "return");
    assert!(a.ledger.history().events.is_empty());
    assert_eq!(a.snapshot()["held"], 18);
}

#[test]
fn restoring_a_lost_latch_does_not_erase_the_failure() {
    let (mut a, mut f) = proof();
    let latch = a.drivers[0].latch.key().to_owned();
    f.observations.remove(&latch);
    a.sample(&f, 1, None).unwrap();
    f.observations.insert(latch, 0.08);
    for tick in 2..=60 {
        a.sample(&f, tick, None).unwrap();
    }
    a.sample(&f, 61, Some(true)).unwrap();
    assert_eq!(a.status, "blocked");
    assert_eq!(a.trace[0]["cause"], a.joints[0].part);
    assert!(a.ledger.history().events.is_empty());
}

#[test]
fn sparse_contact_reports_cannot_prove_release() {
    let (mut a, mut f) = proof();
    f.observations.remove("body_contact_pairs_complete");
    assert!(a.sample(&f, 1, None).is_err());
}

#[test]
fn missing_bed_cannot_prove_release_at_the_proof_boundary() {
    let (mut a, mut f) = proof();
    for tick in 1..=50 {
        a.sample(&f, tick, None).unwrap();
    }
    assert!(f
        .observations
        .remove(&format!("body:{}:x_mm", a.plan.bed))
        .is_some());
    assert!(a.sample(&f, 51, Some(true)).is_err());
    assert_eq!(a.snapshot()["phase"], "proof");
    assert!(a.ledger.history().events.is_empty());
}

#[test]
fn product_lineage_includes_the_output_without_crediting_an_extra_part() {
    let (mut a, _) = proof();
    let pending = a.snapshot();
    assert_eq!(pending["lineage"], json!([]));
    assert_eq!(pending["input_ids"], json!([]));
    a.assemble(1).unwrap();
    let inputs: Vec<_> = a.plan.kit.iter().map(|c| c.id.clone()).collect();
    let mut ancestry = inputs.clone();
    ancestry.push(a.plan.product.clone());
    ancestry.sort();
    let sequence = Sequence::Assembly(a);
    let mut state = sequence.snapshot();
    let product = &state["assembly"];
    assert_eq!(product["input_ids"], json!(inputs));
    assert_eq!(product["lineage"], json!(ancestry));
    assert_eq!(product["verified"], 18);
    sequence.verify(&state, false, false).unwrap();
    let mut wrong = state.clone();
    wrong["assembly"]["lineage"] = json!(inputs);
    assert!(sequence.verify(&wrong, false, false).is_err());
    state["assembly"]
        .as_object_mut()
        .unwrap()
        .remove("input_ids");
    assert!(sequence.verify(&state, false, false).is_err());
    state["assembly"]["lineage"] = json!(inputs);
    sequence.verify(&state, false, false).unwrap();
    state["assembly"]["lineage"][0] = json!("unknown");
    assert!(sequence.verify(&state, false, false).is_err());
}
