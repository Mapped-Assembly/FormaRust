//! Exercise the installed ten-lane controller with controlled solver readings.
use super::*;

fn line() -> (Batch, Live, Feedback) {
    macro_rules! input {
        ($name:literal) => {
            serde_json::from_str(include_str!(concat!(
                "../../../../../fixtures/projects126/transfer-line/",
                $name,
                ".json"
            )))
            .unwrap()
        };
    }
    let config: Value = input!("configuration");
    let mut observations = Map::from([
        ("contact_pairs_complete".into(), 1.),
        ("body_contact_pairs_complete".into(), 1.),
        ("max_penetration_mm".into(), 0.),
    ]);
    for axis in ["x", "y", "z"] {
        observations.insert(format!("body:mount:{axis}_mm"), 0.);
    }
    for lane in 1..=10 {
        for body in ["pusher", "barrier", "support", "carton"] {
            for key in [
                "x_mm",
                "y_mm",
                "z_mm",
                "linear_speed_m_s",
                "angular_speed_rad_s",
            ] {
                observations.insert(format!("body:{body}{lane}:{key}"), 0.);
            }
        }
    }
    let f = Feedback {
        time_s: 0.,
        positions: config["bindings"]
            .as_object()
            .unwrap()
            .keys()
            .map(|k| (k.clone(), 0.))
            .collect(),
        observations,
        fault: None,
        joints: vec![],
    };
    let run = Execution::for_observation(
        &input!("machine-package"),
        &config,
        0.002,
        f.clone(),
        &input!("observation"),
    )
    .unwrap();
    let s = run.interactive.unwrap();
    (s.batch.unwrap(), s.inventory.unwrap(), f)
}

const PUSH: &str = r#"body_contact:["carton2","pusher2"]"#;
const STOP: &str = r#"body_contact:["barrier2","carton2"]"#;

#[test]
fn historical_push_and_a_late_stop_cannot_authorize_clearance() {
    let (mut batch, mut inv, mut f) = line();
    f.observations.insert(PUSH.into(), 3.);
    batch.sample(&f, &mut inv, 1, None).unwrap();
    f.observations.remove(PUSH);
    f.observations.insert(STOP.into(), 3.);
    batch.sample(&f, &mut inv, 2, Some(false)).unwrap();
    assert!(batch.retry.is_none());
    assert_eq!(batch.status, "blocked");
}

#[test]
fn only_a_continuously_loaded_gate_can_retry_at_timeout() {
    // 180 ms at 2 ms per tick needs 91 readings, including both endpoints.
    for (count, gap, expected) in [
        (1, None, false),
        (90, None, false),
        (91, Some(45), false),
        (91, None, true),
    ] {
        let (mut batch, mut inv, mut f) = line();
        f.observations.insert(PUSH.into(), 3.);
        for tick in 1..=count {
            f.observations
                .insert(STOP.into(), if Some(tick) == gap { 0. } else { 3. });
            batch
                .sample(&f, &mut inv, tick, (tick == count).then_some(false))
                .unwrap();
        }
        assert_eq!(batch.retry.is_some(), expected, "count={count} gap={gap:?}");
        if expected {
            assert_eq!(batch.trace[0]["obstruction_n"], json!({"lift2":3.}));
            assert!(batch.goal()["lift2"] > 0.);
            assert_eq!(batch.goal()["lift1"], 0.);
        }
    }
}

#[test]
fn settled_loads_cannot_verify_a_timed_out_stage() {
    let (mut batch, mut inv, mut f) = line();
    f.positions = batch.goal().clone();
    for (load, w) in batch.program.loads.iter().zip(&batch.evidence) {
        for (axis, value) in ["x", "y", "z"].into_iter().zip(load.destination_mm) {
            f.observations
                .insert(format!("body:{}:{axis}_mm", load.payload), value);
        }
        f.observations.insert(w.push.key().into(), 3.);
        f.observations.insert(w.support.key().into(), 3.);
    }
    batch.sample(&f, &mut inv, 1, None).unwrap();
    for w in &batch.evidence {
        f.observations.remove(w.push.key());
    }
    for tick in 2..=92 {
        batch
            .sample(&f, &mut inv, tick, (tick == 92).then_some(false))
            .unwrap();
    }
    let row = &batch.trace[0];
    assert_eq!(batch.status, "blocked");
    assert_eq!(row["motion"], "timed_out");
    assert_eq!(row["verified"], false);
    assert_eq!(row["physical_verified"], true);
}

#[test]
fn opening_holds_do_not_claim_physical_evidence() {
    let (batch, inv, _) = line();
    let state = batch.snapshot(&inv);
    let rows = state["receipts"].as_array().unwrap();
    assert_eq!(rows.len(), 10);
    for row in rows {
        assert_eq!(row["command"]["action"]["kind"], "reserve");
        assert_eq!(row["engine"], "mujoco");
        assert_eq!(row["evidence"], "reservation");
    }
    assert!(inv.state["receipts"][0].get("engine").is_none());
}
