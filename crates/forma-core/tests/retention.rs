//! Independent checks on daily and cumulative water conservation, controls and invalid evidence.
use forma_core::{
    eco::{Document, Model, MoistureRetention, RetentionRun},
    Scene,
};
use serde_json::{json, Value};

fn fixture() -> (Document, Scene) {
    (
        Document::from_json(include_str!("../../../fixtures/eco/retention.json")).unwrap(),
        Scene::from_json(include_str!("../../../fixtures/eco/scene.json")).unwrap(),
    )
}

fn parameters(doc: &mut Document) -> &mut MoistureRetention {
    let Model::MoistureRetention(model) = &mut doc.model else {
        panic!("wrong model")
    };
    model
}

fn value(row: &Value, key: &str) -> f64 {
    row[key].as_f64().unwrap()
}

fn close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-9, "{actual} != {expected}");
}

fn check_ledger(ledger: &Value, previous: f64) -> f64 {
    close(value(ledger, "start_storage_l"), previous);
    let end = value(ledger, "end_storage_l");
    let outputs = [
        "excluded_rain_l",
        "overflow_l",
        "drainage_l",
        "evaporation_l",
    ]
    .map(|k| value(ledger, k));
    assert!(outputs.iter().all(|x| *x >= 0.));
    close(
        previous + value(ledger, "rainfall_l") + value(ledger, "irrigation_l"),
        end + outputs.iter().sum::<f64>(),
    );
    close(value(ledger, "balance_residual_l"), 0.);
    end
}

#[test]
fn every_day_conserves_water_and_transports_the_previous_inventory() {
    let (doc, scene) = fixture();
    let result = doc.evaluate(Some(&scene)).unwrap();
    assert_eq!(result, doc.evaluate(Some(&scene)).unwrap());
    let scenarios = result["scenarios"].as_array().unwrap();
    assert_eq!(scenarios.len(), 5);
    for case in scenarios {
        close(value(&case["medium"], "area_m2"), 4.29);
        close(value(&case["medium"], "saturation_l"), 424.71);
        let (mut a, mut b) = (255., 255.);
        let rows = case["daily"].as_array().unwrap();
        assert_eq!(rows.len(), 7);
        for (i, row) in rows.iter().enumerate() {
            assert_eq!(row["day"], i + 1);
            assert_eq!(row["uncovered"], scenarios[0]["daily"][i]["uncovered"]);
            for k in ["rainfall_l", "irrigation_l"] {
                assert_eq!(row["uncovered"][k], row["covered"][k]);
            }
            a = check_ledger(&row["uncovered"], a);
            b = check_ledger(&row["covered"], b);
            close(value(row, "retention_delta_l"), b - a);
        }
        let s = &case["summary"];
        close(check_ledger(&s["uncovered"], 255.), a);
        close(check_ledger(&s["covered"], 255.), b);
        close(value(s, "retention_delta_l"), b - a);
        close(value(s, "avoided_losses_l"), b - a);
        close(value(s, "delta_residual_l"), 0.);
    }
    assert_eq!(scenarios[0]["summary"]["status"], "passed");
    assert!(value(&scenarios[3]["summary"], "retention_delta_l") < 0.);
    assert_eq!(scenarios[3]["summary"]["status"], "failed");
    assert_eq!(
        scenarios[4]["summary"]["covered"],
        scenarios[4]["summary"]["uncovered"]
    );
    assert_eq!(scenarios[4]["summary"]["status"], "failed");
}

#[test]
fn live_rows_are_exact_prefixes_and_gain_does_not_decide_early() {
    let (doc, scene) = fixture();
    let batch = doc.evaluate(Some(&scene)).unwrap();
    let mut run = RetentionRun::from_json(
        include_str!("../../../fixtures/projects126/moisture/retention.json"),
        include_str!("../../../fixtures/projects126/moisture/scene.json"),
    )
    .unwrap();
    assert_eq!(run.days(), 7);
    run.advance(0).unwrap();
    for tick in 0..=7 {
        assert_eq!(run.tick(), tick as u64);
        let live = run.snapshot();
        assert_eq!(live["medium"], batch["scenarios"][0]["medium"]);
        assert_eq!(live["required_gain_l"], 20.);
        assert_eq!(live["scenarios"].as_array().unwrap().len(), 5);
        for (i, case) in live["scenarios"].as_array().unwrap().iter().enumerate() {
            let expected = &batch["scenarios"][i];
            let rows = expected["daily"].as_array().unwrap();
            assert_eq!(case["id"], expected["id"]);
            assert_eq!(case["daily"].as_array().unwrap(), &rows[..tick]);
            for arm in ["covered", "uncovered"] {
                let end = check_ledger(&case[arm], 255.);
                if tick == 0 {
                    close(end, 255.);
                } else {
                    close(end, value(&rows[tick - 1][arm], "end_storage_l"));
                }
            }
            if tick < 7 {
                assert_eq!(case.get("status"), Some(&Value::Null));
            } else {
                for (key, expected_value) in expected["summary"].as_object().unwrap() {
                    assert_eq!(case[key], *expected_value);
                }
            }
        }
        if tick == 3 {
            assert!(value(&live["scenarios"][0], "retention_delta_l") > 20.);
        }
        if tick < 7 {
            assert!(run.result().is_err());
            run.advance(1).unwrap();
        }
    }
    run.advance(u64::MAX).unwrap();
    assert_eq!(run.tick(), 7);
    assert_eq!(run.result().unwrap(), batch);
}

#[test]
fn a_later_overflow_is_detected_only_at_that_step_and_keeps_the_last_good_day() {
    let (mut doc, scene) = fixture();
    parameters(&mut doc).days[1].rainfall_mm = f64::MAX;
    let mut run = RetentionRun::from_json(
        &serde_json::to_string(&doc).unwrap(),
        &scene.to_json().unwrap(),
    )
    .unwrap();
    run.advance(1).unwrap();
    let first_day = run.snapshot();
    assert!(run.advance(6).is_err());
    assert_eq!(run.snapshot(), first_day);
    assert!(run.result().is_err());
}

#[test]
fn one_day_closes_analytically_including_runoff_and_drainage() {
    let (mut doc, scene) = fixture();
    let model = parameters(&mut doc);
    model.covers.truncate(1);
    model.covers[0].evaporation_transmission_fraction = 0.5;
    model.covers[0].rain_transmission_fraction = 0.5;
    model.days.truncate(1);
    model.days[0].rainfall_mm = 100.;
    model.days[0].irrigation_l = 10.;
    model.days[0].potential_evaporation_mm = 2.;
    model.required_gain_l = 4.;
    let result = doc.evaluate(Some(&scene)).unwrap();
    let s = &result["scenarios"][0]["summary"];
    // 943.8 L bulk, 424.71 L saturated and 264.264 L at field capacity.
    close(value(&s["covered"], "excluded_rain_l"), 214.5);
    close(value(&s["covered"], "overflow_l"), 54.79);
    close(value(&s["covered"], "drainage_l"), 80.223);
    close(value(&s["covered"], "end_storage_l"), 340.197);
    close(value(&s["uncovered"], "end_storage_l"), 335.907);
    close(value(s, "retention_delta_l"), 4.29);
    assert_eq!(s["status"], "passed");
}

#[test]
fn dryout_caps_actual_loss_and_renaming_cannot_create_gain() {
    let (mut doc, scene) = fixture();
    let m = parameters(&mut doc);
    m.initial_storage_l = 1.;
    m.days.truncate(2);
    for day in &mut m.days {
        day.irrigation_l = 0.;
        day.rainfall_mm = 0.;
        day.potential_evaporation_mm = 1000.;
    }
    m.covers.reverse();
    m.covers[0].id = "renamed".into();
    let r = doc.evaluate(Some(&scene)).unwrap();
    for case in r["scenarios"].as_array().unwrap() {
        let s = &case["summary"];
        close(value(&s["covered"], "evaporation_l"), 1.);
        close(value(&s["covered"], "end_storage_l"), 0.);
        close(value(s, "retention_delta_l"), 0.);
        assert_eq!(s["status"], "failed");
    }
}

#[test]
fn invalid_studies_and_invented_outcomes_do_not_produce_evidence() {
    let (doc, scene) = fixture();
    assert!(doc.evaluate(None).is_err());
    let mut stale = scene.clone();
    stale.revision += 1;
    assert_eq!(
        doc.evaluate(Some(&stale)).unwrap_err().code,
        "REVISION_CONFLICT"
    );
    let changes: &[fn(&mut MoistureRetention)] = &[
        |m| m.days.clear(),
        |m| m.days[2].day = 2,
        |m| m.days[1].rainfall_mm = f64::MAX,
        |m| m.days[2].irrigation_l = -1.,
        |m| m.days[0].potential_evaporation_mm = f64::NAN,
        |m| m.covers.clear(),
        |m| m.covers.push(m.covers[0].clone()),
        |m| m.covers[0].rain_transmission_fraction = 1.1,
        |m| m.covers[0].evaporation_transmission_fraction = -0.01,
        |m| m.porosity = 0.25,
        |m| m.field_capacity_fraction = 0.,
        |m| m.initial_storage_l = 425.,
        |m| m.daily_drainage_fraction = 1.2,
        |m| m.medium_source_digest.push('a'),
        |m| m.medium_instance_id = "bed-1-2-medium".into(),
        |m| m.required_gain_l = 0.,
        |m| m.days = vec![m.days[0].clone(); 10001],
    ];
    for (i, change) in changes.iter().enumerate() {
        let mut altered = doc.clone();
        change(parameters(&mut altered));
        assert!(altered.evaluate(Some(&scene)).is_err(), "invalid case {i}");
    }
    let mut raw = serde_json::to_value(&doc).unwrap();
    raw["model"]["parameters"]["covers"][0]["status"] = json!("passed");
    assert!(Document::from_json(&raw.to_string()).is_err());
}
