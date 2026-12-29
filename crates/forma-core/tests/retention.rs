//! Independent checks on daily and cumulative water conservation, controls and invalid evidence.
use forma_core::{
    eco::{Document, Model, MoistureRetention},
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
