//! Regression evidence from both preexisting Python models, without a second solver.
use forma_core::{
    eco::{Document, Model},
    Scene,
};
use serde_json::{json, Value};

fn water() -> (Document, Scene) {
    (
        Document::from_json(include_str!("../../../fixtures/eco/water.json")).unwrap(),
        Scene::from_json(include_str!("../../../fixtures/eco/scene.json")).unwrap(),
    )
}
fn tracer() -> Document {
    Document::from_json(include_str!("../../../fixtures/eco/tracer.json")).unwrap()
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-9 + b.abs() * 1e-12, "{a} != {b}");
}
fn equivalent(a: &Value, b: &Value) {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => close(a.as_f64().unwrap(), b.as_f64().unwrap()),
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len());
            for (a, b) in a.iter().zip(b) {
                equivalent(a, b);
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            assert_eq!(a.len(), b.len());
            for (k, b) in b {
                equivalent(&a[k], b);
            }
        }
        _ => assert_eq!(a, b),
    }
}
#[test]
fn all_six_water_scenarios_match_every_reference_field() {
    let (d, s) = water();
    let result = d.evaluate(Some(&s)).unwrap();
    let expected: Value =
        serde_json::from_str(include_str!("../../../fixtures/eco/water-reference.json")).unwrap();
    equivalent(&result["scenarios"], &expected["scenarios"]);
    assert_eq!(result, d.evaluate(Some(&s)).unwrap());
    let decoded = Document::from_json(&serde_json::to_string(&d).unwrap()).unwrap();
    assert_eq!(result, decoded.evaluate(Some(&s)).unwrap());
}
#[test]
fn every_tracer_inventory_matches_saved_csv() {
    let result = tracer().evaluate(None).unwrap();
    let mut lines = include_str!("../../../fixtures/eco/tracer-reference.csv").lines();
    let headers: Vec<_> = lines.next().unwrap().split(',').collect();
    for line in lines {
        let columns: Vec<_> = line.split(',').collect();
        let scenario = result["scenarios"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == columns[0])
            .unwrap();
        let day: usize = columns[1].parse().unwrap();
        let mut total = 0.0;
        for (key, number) in headers[2..].iter().zip(&columns[2..]) {
            let actual = scenario["daily"][day]["mass_kg"][key].as_f64().unwrap();
            close(actual, number.parse().unwrap());
            assert!(actual >= 0.0);
            total += actual;
        }
        close(total, 100.0);
    }
    assert_eq!(result, tracer().evaluate(None).unwrap());
    assert_eq!(
        result["scenarios"][0]["daily"][1]["mass_kg"]["source_soil"],
        99.5
    );
    assert_eq!(
        result["scenarios"][0]["daily"][1]["mass_kg"]["downgradient_aquifer"],
        0.0
    );
}
#[test]
fn water_hand_calculations_and_bounds() {
    let (d, s) = water();
    let r = d.evaluate(Some(&s)).unwrap();
    assert_eq!(r["scenarios"][0]["summary"]["first_shortage_day"], 7);
    close(
        r["scenarios"][1]["summary"]["end_storage_l"]
            .as_f64()
            .unwrap(),
        410.0,
    );
    close(
        r["scenarios"][3]["daily"][0]["overflow_l"]
            .as_f64()
            .unwrap(),
        910.0,
    );
    close(
        r["scenarios"][4]["daily"][0]["unmet_net_demand_l"]
            .as_f64()
            .unwrap(),
        112.5,
    );
    for scenario in r["scenarios"].as_array().unwrap() {
        for row in scenario["daily"].as_array().unwrap() {
            let n = |k: &str| row[k].as_f64().unwrap();
            assert!((0.0..=2000.0).contains(&n("end_storage_l")));
            close(
                n("start_storage_l") + n("captured_l") + n("external_supply_l"),
                n("end_storage_l")
                    + n("overflow_l")
                    + n("storage_loss_l")
                    + n("gross_irrigation_l"),
            );
        }
    }
}
#[test]
fn direct_rain_and_storage_losses_preserve_original_case() {
    let (mut d, s) = water();
    let Model::WaterBudget(w) = &mut d.model else {
        panic!()
    };
    w.storage_loss_fraction_per_day = 0.1;
    w.scenarios.truncate(1);
    w.scenarios[0].initial_storage_l = 100.0;
    w.scenarios[0].days.truncate(1);
    let day = &mut w.scenarios[0].days[0];
    day.rainfall_mm = 5.0;
    day.effective_rainfall_mm = 5.0;
    let r = d.evaluate(Some(&s)).unwrap();
    let row = &r["scenarios"][0]["daily"][0];
    close(row["captured_l"].as_f64().unwrap(), 48.0);
    close(row["storage_loss_l"].as_f64().unwrap(), 14.8);
    close(row["end_storage_l"].as_f64().unwrap(), 133.2);
    close(row["gross_irrigation_l"].as_f64().unwrap(), 0.0);
}
#[test]
fn rejects_invalid_water_and_stale_bindings() {
    let (d, s) = water();
    let original = serde_json::to_value(&d).unwrap();
    for (path, value) in [
        ("/schema_id", json!("future")),
        ("/scene/revision", json!(s.revision + 1)),
        ("/scene/entity_ids/0", json!("missing")),
        ("/model/parameters/irrigation_efficiency", json!(0)),
        ("/model/parameters/runoff_coefficient", json!(1.1)),
        (
            "/model/parameters/scenarios/0/initial_storage_l",
            json!(2001),
        ),
        ("/model/parameters/scenarios/0/days/1/day", json!(3)),
        (
            "/model/parameters/scenarios/0/days/0/effective_rainfall_mm",
            json!(1),
        ),
        ("/model/parameters/beds/0/area_m2", json!(100)),
        ("/model/parameters/beds/0/delivery_l_min", json!(-1)),
        ("/model/parameters/beds/0/instance_id", json!("bed-1-2")),
        ("/model/parameters/scenarios", json!([])),
    ] {
        let mut bad = original.clone();
        *bad.pointer_mut(path).unwrap() = value;
        let bad: Document = serde_json::from_value(bad).unwrap();
        assert!(bad.evaluate(Some(&s)).is_err(), "accepted {path}");
    }
    assert!(d.evaluate(None).is_err());
    let mut bad = d.clone();
    bad.scene = None;
    assert!(bad.evaluate(None).is_err());
    let mut changed = s.clone();
    changed.assets[0].dimensions_xyz_m[0] = f64::NAN;
    assert!(d.evaluate(Some(&changed)).is_err());
    let mut bad = d;
    let Model::WaterBudget(w) = &mut bad.model else {
        panic!()
    };
    w.scenarios[0].days[0].eto_mm = f64::NAN;
    assert!(bad.evaluate(Some(&s)).is_err());
}
#[test]
fn rejects_invalid_tracer_graph_units_rates_and_work() {
    let original = serde_json::to_value(tracer()).unwrap();
    for (path, value) in [
        ("/model/parameters/mass_unit", json!("g")),
        ("/model/parameters/step_days", json!(2)),
        ("/model/parameters/duration_days", json!(1000000)),
        ("/model/parameters/regions", json!([])),
        ("/model/parameters/regions/0/initial_mass_kg", json!(-1)),
        (
            "/model/parameters/regions/0/id",
            json!("upgradient_aquifer"),
        ),
        ("/model/parameters/exchanges/0/to", json!("missing")),
        ("/model/parameters/exchanges/0/to", json!("source_soil")),
        ("/model/parameters/exchanges/0/fraction_per_day", json!(1.1)),
        (
            "/model/parameters/exchanges/3/fraction_per_day",
            json!(0.99),
        ),
        (
            "/model/parameters/exchanges/3/enabled_in",
            json!(["missing"]),
        ),
    ] {
        let mut bad = original.clone();
        *bad.pointer_mut(path).unwrap() = value;
        let bad: Document = serde_json::from_value(bad).unwrap();
        assert!(bad.evaluate(None).is_err(), "accepted {path}");
    }
    let mut bad = tracer();
    let Model::ConservativeTracer(t) = &mut bad.model else {
        panic!()
    };
    t.regions[0].initial_mass_kg = f64::INFINITY;
    assert!(bad.evaluate(None).is_err());
}
#[test]
fn renamed_unseen_topology_and_zero_duration() {
    let mut d = tracer();
    let Model::ConservativeTracer(t) = &mut d.model else {
        panic!()
    };
    t.regions.truncate(3);
    for (i, r) in t.regions.iter_mut().enumerate() {
        r.id = format!("unseen-{i}");
        r.initial_mass_kg = if i == 0 { 8.0 } else { 0.0 };
    }
    t.exchanges = vec![forma_core::eco::Exchange {
        id: "new".into(),
        from: "unseen-0".into(),
        to: "unseen-2".into(),
        fraction_per_day: 0.25,
        enabled_in: None,
    }];
    t.scenarios = vec!["custom".into()];
    t.duration_days = 1;
    let r = d.evaluate(None).unwrap();
    close(
        r["scenarios"][0]["daily"][1]["mass_kg"]["unseen-2"]
            .as_f64()
            .unwrap(),
        2.0,
    );
    let Model::ConservativeTracer(t) = &mut d.model else {
        panic!()
    };
    t.duration_days = 0;
    assert_eq!(
        d.evaluate(None).unwrap()["scenarios"][0]["daily"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}
#[test]
fn strict_unknown_fields_and_derived_overflow_rejected() {
    let mut value = serde_json::to_value(tracer()).unwrap();
    value["model"]["parameters"]["invented"] = json!(true);
    assert!(Document::from_json(&value.to_string()).is_err());
    let (mut d, s) = water();
    let Model::WaterBudget(w) = &mut d.model else {
        panic!()
    };
    w.scenarios[0].days[0].rainfall_mm = f64::MAX;
    assert!(d.evaluate(Some(&s)).is_err());
}

#[test]
fn existing_scene_colors_round_trip_and_invalid_colors_fail() {
    let (_, s) = water();
    assert!(s.assets.iter().all(|a| a.color_rgb.is_some()));
    assert_eq!(s, Scene::from_json(&s.to_json().unwrap()).unwrap());
    for color in [[-0.1, 0.0, 0.0], [1.1, 0.0, 0.0], [f64::NAN, 0.0, 0.0]] {
        let mut invalid = s.clone();
        invalid.assets[0].color_rgb = Some(color);
        assert!(invalid.validate().is_err());
    }
}
