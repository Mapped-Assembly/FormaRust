//! Admission tests for the factory boundary. Physical success is exercised with MuJoCo.
use forma_core::{
    execution::{Execution, Feedback},
    factory,
};
use serde_json::{json, Value};

fn fixture() -> (Value, Value, Value) {
    (
        serde_json::from_str(include_str!(
            "../../../fixtures/feedback-transfer/machine-package.json"
        ))
        .unwrap(),
        serde_json::from_str(include_str!(
            "../../../fixtures/feedback-transfer/task.json"
        ))
        .unwrap(),
        serde_json::from_str(include_str!(
            "../../../fixtures/feedback-transfer/configuration.json"
        ))
        .unwrap(),
    )
}
fn open(pkg: &Value, task: &Value, cfg: &Value) -> Result<Execution, forma_core::Error> {
    let initial = Feedback {
        time_s: 0.,
        positions: [("slide".into(), 0.)].into(),
        observations: pkg["actions"][0]["completion"]["conditions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| (c["observation"].as_str().unwrap().to_owned(), 0.))
            .collect(),
        fault: None,
        joints: vec![],
    };
    Execution::new(pkg, task, cfg, 0.002, initial)
}
#[test]
fn clock_and_injected_receipts_cannot_authorize_motion() {
    let (_, task, _) = fixture();
    let mut r = json!({"project":task["factory"]["project"],"until":u32::MAX});
    let run =
        |v: &Value| serde_json::from_str::<Value>(&factory::run_json(&v.to_string())).unwrap();
    assert_eq!(run(&r)["error"]["code"], "JOB");
    r["project"]["jobs"][0]["duration"] = json!(1);
    assert_eq!(run(&r)["error"]["code"], "VIRTUAL_ONLY");
    r["receipts"] = json!([{"status":"completed"}]);
    assert_eq!(run(&r)["error"]["code"], "SCHEMA");
}
#[test]
fn missing_or_wrong_binding_fails_closed() {
    let (mut pkg, task, cfg) = fixture();
    for (key, value) in [
        ("resource", json!("packing")),
        ("duration", json!(1)),
        ("arrival", json!(10)),
    ] {
        let mut t = task.clone();
        t["factory"]["project"]["jobs"][0][key] = value;
        assert!(open(&pkg, &t, &cfg).is_err());
    }
    let mut t = task.clone();
    t["factory"]["project"]["jobs"][0]["action"]["id"] = json!("blank");
    assert!(open(&pkg, &t, &cfg).is_err());
    pkg["actions"][0]["completion"]["conditions"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    assert!(open(&pkg, &task, &cfg).is_err());
}
#[test]
fn cancellation_keeps_load_reserved_until_reconciled() {
    let (pkg, task, cfg) = fixture();
    let mut run = open(&pkg, &task, &cfg).unwrap();
    run.start().unwrap();
    run.cancel();
    let state = &run.snapshot()["factory"];
    assert_eq!(state["status"], "reconciliation_required");
    assert_eq!(
        state["running"]["transfer"]["locks"],
        json!(["entity/carton"])
    );
    assert_eq!(state["ledger"]["active"]["carton"]["at"], "infeed");
    assert_eq!(state["pending"], json!(["dispatch"]));
    assert!(state["gate"]["receipt_index"].is_null());
    assert!(run.start().is_err());
}

// A round trip distinguishes displacement since reservation from displacement
// since model load. The same axis must start its second ramp at the last target.
fn round_trip() -> (Value, Value, Value) {
    let (mut pkg, mut task, cfg) = fixture();
    let mut outbound = pkg["actions"][0].clone();
    outbound["action_id"] = json!("transfer");
    let mut back = outbound.clone();
    back["action_id"] = json!("return");
    for c in back["completion"]["conditions"].as_array_mut().unwrap() {
        if c["observation"] == "body:carton:x_mm" {
            c["value"] = json!(if c["operator"] == "gte" { 25 } else { 31 });
        }
    }
    pkg["actions"] = json!([outbound, back]);
    task["actions"] = json!([
        {"action_id":"transfer","parameters":{"position":100}},
        {"action_id":"return","parameters":{"position":0}}
    ]);
    let factory = &mut task["factory"];
    factory["pipeline"] = json!({"following":["return"],"support":"deck","minimum_support_n":0.7});
    let job = factory["project"]["jobs"][0].clone();
    let mut next = job.clone();
    next["id"] = json!("return");
    next["at"] = job["action"]["to"].clone();
    next["after"] = json!(["transfer"]);
    next["action"]["to"] = json!("infeed");
    factory["project"]["jobs"] = json!([job, next]);
    (pkg, task, cfg)
}

struct Samples {
    time: f64,
    previous: f64,
    defect: &'static str,
}

impl Samples {
    fn read(&self, position: f64, returning: bool) -> Feedback {
        let defect = if returning { self.defect } else { "" };
        let x = if defect == "stale" {
            123.
        } else {
            28. + 0.95 * position
        };
        let mut f = Feedback {
            time_s: self.time,
            positions: [("slide".into(), position)].into(),
            observations: Default::default(),
            fault: None,
            joints: vec![],
        };
        for (key, v) in [
            ("body:carton:x_mm", x),
            ("body:carton:y_mm", 0.),
            ("body:carton:z_mm", 15.),
            ("body:carton:travel_mm", x - 28.),
            ("body:carton:linear_speed_m_s", 0.),
            ("body:carton:angular_speed_rad_s", 0.),
            ("body:deck:x_mm", 0.),
            ("body:shuttle:x_mm", position),
            ("contact_pairs_complete", 1.),
            (
                "body_contact_pairs_complete",
                if defect == "incomplete" { 0. } else { 1. },
            ),
            (
                r#"body_contact:["carton","deck"]"#,
                if defect == "unsupported" { 0. } else { 0.8 },
            ),
            (
                r#"body_contact:["carton","shuttle"]"#,
                if defect == "held" || (defect != "miss" && position > 0. && position < 100.) {
                    1.
                } else {
                    0.
                },
            ),
        ] {
            f.observations.insert(key.into(), v);
        }
        f
    }
}

impl forma_core::execution::Physics for Samples {
    fn step(
        &mut self,
        controls: &std::collections::BTreeMap<String, f64>,
    ) -> Result<Feedback, forma_core::Error> {
        let position = controls["slide"];
        assert!((position - self.previous).abs() <= 0.66);
        self.time += 0.01;
        let reading = self.read(position, position < self.previous || position == 0.);
        self.previous = position;
        Ok(reading)
    }
}

#[test]
fn each_reservation_needs_fresh_motion_contact_release_and_support() {
    for defect in [
        "",
        "stale",
        "miss",
        "held",
        "unsupported",
        "incomplete",
        "cancel",
    ] {
        let (mut pkg, task, cfg) = round_trip();
        if defect == "stale" {
            // Old destination and old global travel would appear to pass.
            pkg["actions"][1]["completion"] = pkg["actions"][0]["completion"].clone();
        }
        let mut engine = Samples {
            time: 0.,
            previous: 0.,
            defect,
        };
        let mut run = Execution::new(&pkg, &task, &cfg, 0.01, engine.read(0., false)).unwrap();
        run.start().unwrap();
        for _ in 0..60 {
            if run.advance(0.1, &mut engine).is_err() {
                break;
            }
            if defect == "cancel" && engine.time > 2. {
                run.cancel();
                break;
            }
        }
        let state = run.snapshot();
        let f = &state["factory"];
        if defect.is_empty() {
            assert_eq!(state["status"], "completed");
            assert_eq!(f["ledger"]["active"]["carton"]["at"], "infeed");
            assert_eq!(state["receipts"][1]["leg"]["displacement_mm"], 95.);
        } else {
            assert_eq!(f["status"], "reconciliation_required", "{defect}");
            assert_eq!(state["receipts"].as_array().unwrap().len(), 1);
            assert!(f["gates"]["return"].is_null());
            assert_eq!(f["running"]["return"]["locks"], json!(["entity/carton"]));
        }
    }
}

#[test]
fn reject_ambiguous_or_unreachable_pipeline() {
    let (pkg, task, cfg) = round_trip();
    let engine = Samples {
        time: 0.,
        previous: 0.,
        defect: "",
    };
    for (path, value) in [
        ("/factory/project/jobs/1/after", json!([])),
        ("/factory/project/jobs/1/at", json!("infeed")),
        ("/factory/project/resources/shuttle", json!(2)),
        ("/factory/pipeline/following", json!(["transfer"])),
        ("/factory/pipeline/support", json!("shuttle")),
        ("/factory/pipeline/minimum_support_n", json!(0)),
    ] {
        let mut bad = task.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert!(
            Execution::new(&pkg, &bad, &cfg, 0.01, engine.read(0., false)).is_err(),
            "{path}"
        );
    }
}

impl forma_core::execution::stream::SupplyWorld for Samples {
    fn current(&self) -> Feedback {
        self.read(self.previous, false)
    }
    fn supply(
        &mut self,
        slots: &[forma_core::lifecycle::Opening],
    ) -> Result<Feedback, forma_core::Error> {
        assert_eq!(slots.len(), 1);
        Ok(self.current())
    }
}

#[test]
fn supply_is_ordered_and_faults_latch_before_slot_reuse() {
    use forma_core::execution::stream::{Delivery, Stream};
    let delivery = |sequence| Delivery {
        sequence,
        lot: "source".into(),
        destination: "truck".into(),
    };
    for defect in ["", "held"] {
        let (pkg, mut task, cfg) = round_trip();
        task["factory"]["project"]["initial"]
            .as_array_mut()
            .unwrap()
            .truncate(1);
        let engine = Samples {
            time: 0.,
            previous: 0.,
            defect,
        };
        let mut session = Stream::new(pkg, task, cfg, 0.01, engine).unwrap();
        assert!(session.deliver(delivery(2)).is_err());
        let first = session.deliver(delivery(1)).unwrap();
        assert!(session.deliver(delivery(1)).is_err());
        if defect == "held" {
            assert!(session.blocked());
            assert_eq!(first["status"], "reconciliation_required");
            assert!(session.deliver(delivery(2)).is_err());
            assert!(first["ledger"]["active"]["1/carton"].is_object());
        } else {
            assert_eq!(first["status"], "dispatched");
            let second = session.deliver(delivery(2)).unwrap();
            assert_eq!(first["digest"], second["previous"]);
            assert_eq!(first["end_s"], second["start_s"]);
            assert_eq!(
                second["ledger"]["history"]["events"][0]["action"]["entity"]["id"],
                "2/carton"
            );
        }
    }
}

impl forma_core::execution::stream::rolling::RollingWorld for Samples {
    fn preview_supply(
        &self,
        _: &[forma_core::lifecycle::Opening],
    ) -> Result<Feedback, forma_core::Error> {
        let mut sample = self.read(0., false);
        if self.defect == "obstructed" {
            sample
                .observations
                .insert(r#"body_contact:["carton","other_machine"]"#.into(), 1.);
        }
        Ok(sample)
    }
}

#[test]
fn rolling_rejects_obstructed_inlet_without_consuming_delivery_or_time() {
    use forma_core::execution::stream::{rolling::Rolling, Delivery};
    let (pkg, mut task, cfg) = round_trip();
    task["factory"]["project"]["initial"]
        .as_array_mut()
        .unwrap()
        .truncate(1);
    let engine = Samples {
        time: 0.,
        previous: 0.,
        defect: "obstructed",
    };
    let mut line = Rolling::new(pkg, vec![task], cfg, 0.01, engine).unwrap();
    let opening = line.snapshot();
    let e = line
        .supply(
            "carton",
            Delivery {
                sequence: 1,
                lot: "source".into(),
                destination: "truck".into(),
            },
        )
        .unwrap_err();
    assert!(e.to_string().contains("obstructed"));
    assert_eq!(line.snapshot(), opening);
}

#[test]
fn stream_dispatch_uses_the_local_sample_clock_without_a_phantom_millisecond() {
    use forma_core::execution::stream::{Delivery, Stream};
    let (pkg, mut task, cfg) = round_trip();
    task["factory"]["project"]["initial"]
        .as_array_mut()
        .unwrap()
        .truncate(1);
    // Adding 10 ms at a 64 s origin rounds slightly upward on every step.
    let engine = Samples {
        time: 64.,
        previous: 0.,
        defect: "",
    };
    let mut session = Stream::new(pkg, task, cfg, 0.01, engine).unwrap();
    for sequence in 1..=2 {
        let result = session
            .deliver(Delivery {
                sequence,
                lot: "source".into(),
                destination: "truck".into(),
            })
            .unwrap();
        assert_eq!(result["status"], "dispatched");
        let events = result["ledger"]["history"]["events"].as_array().unwrap();
        assert_eq!(events[0]["tick"], 0);
        let dispatch = events.last().unwrap();
        assert_eq!(dispatch["action"]["kind"], "dispatch");
        let local = result["boundary"]["time_s"].as_f64().unwrap();
        let steps = (local / 0.01).round() as u64;
        assert!(local * 1000. > (steps * 10) as f64);
        assert_eq!(dispatch["tick"], steps * 10);
    }
}
