use forma_core::{
    execution::{Execution, Feedback, Physics},
    grasp::{self, CollisionSample, ContactSample, GraspGoal},
    observation::ObservationRequest,
    Error,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

fn fixture() -> (Execution, Value, ObservationRequest, GraspGoal) {
    let config: Value = serde_json::from_str(include_str!(
        "../../../fixtures/grasp-gantry/configuration.json"
    ))
    .unwrap();
    let package: Value = serde_json::from_str(include_str!(
        "../../../fixtures/grasp-gantry/machine-package.json"
    ))
    .unwrap();
    let request: ObservationRequest = serde_json::from_str(include_str!(
        "../../../fixtures/grasp-gantry/observation.json"
    ))
    .unwrap();
    let positions = config["definition"]["axes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| {
            (
                a["axis_id"].as_str().unwrap().to_owned(),
                a["neutral"].as_f64().unwrap(),
            )
        })
        .collect();
    let execution = Execution::interactive(
        &package,
        &config,
        0.002,
        Feedback {
            time_s: 0.0,
            positions,
            observations: BTreeMap::from([
                ("max_penetration_mm".into(), 0.0),
                ("body:jaw_a:x_mm".into(), 0.0),
                ("body:jaw_b:x_mm".into(), 0.0),
                ("body:payload:x_mm".into(), 220.0),
            ]),
            fault: None,
            joints: vec![],
        },
        request.identity.epoch.clone(),
        request.scope.axes.clone(),
        config["interactive_actions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect(),
    )
    .unwrap();
    let goal: GraspGoal=serde_json::from_value(json!({
        "epoch":"gantry","expected_revision":0,"object_id":"cube","position_scene_m":[0.22,0.015,-0.025],
        "open_action_id":"open_gripper","open_parameters":{},"close_action_id":"close_gripper",
        "close_parameters":{"position":0},"dynamic":true
    })).unwrap();
    (execution, config, request, goal)
}
fn contact(body: &str, geom: &str, distance_m: f64) -> ContactSample {
    ContactSample {
        bodies: [body.into(), "payload".into()],
        geoms: [geom.into(), "payload_geom".into()],
        distance_m,
    }
}
fn sample(contacts: Vec<ContactSample>, complete: bool) -> CollisionSample {
    CollisionSample {
        robot_bodies: BTreeSet::from(["carriage_z".into()]),
        complete,
        contacts,
    }
}

#[test]
fn bounded_geometry_distinguishes_candidate_empty_partial_and_obstacle() {
    let (e, c, r, g) = fixture();
    let preview = grasp::prepare(&e, &c, &r, &g).unwrap();
    let before = e.snapshot();
    let targets = BTreeMap::from([("u".into(), 220.0), ("v".into(), 25.0), ("w".into(), 15.0)]);
    let candidate = grasp::screen(&preview, &targets, |q| {
        Ok(sample(
            if q["a"] < 15.0 {
                vec![
                    contact("jaw_a", "pad_a", 0.0),
                    contact("jaw_b", "pad_b", 0.0),
                ]
            } else {
                vec![]
            },
            true,
        ))
    })
    .unwrap();
    assert_eq!(candidate["status"], "bilateral_geometry_candidate");
    assert_eq!(candidate["dynamic_grasp_verified"], false);
    assert!(candidate["samples"].as_u64().unwrap() <= 513);
    let empty = grasp::screen(&preview, &targets, |_| Ok(sample(vec![], true))).unwrap();
    assert_eq!(empty["status"], "no_bilateral_contact_found");
    let partial = grasp::screen(&preview, &targets, |_| Ok(sample(vec![], false))).unwrap();
    assert_eq!(partial["status"], "indeterminate");
    let hidden = grasp::screen(&preview, &targets, |_| {
        Ok(sample(
            vec![ContactSample {
                bodies: ["carriage_z".into(), "obstacle".into()],
                geoms: ["hidden-link".into(), "hidden-obstacle".into()],
                distance_m: -0.004,
            }],
            true,
        ))
    })
    .unwrap();
    assert_eq!(hidden["status"], "geometric_interference");
    assert!(hidden["first_excess"]["geometry_pair"].is_null());
    assert_eq!(hidden["first_excess"]["geometry_pair_withheld"], true);
    assert!(!hidden.to_string().contains("hidden-link"));
    let nan = grasp::screen(&preview, &targets, |_| {
        Ok(sample(vec![contact("jaw_a", "pad_a", f64::NAN)], true))
    })
    .unwrap();
    assert_eq!(nan["status"], "indeterminate");
    assert_eq!(e.snapshot(), before);
}

#[test]
fn stale_scope_action_and_overlapping_axis_queries_fail_without_mutation() {
    let (e, c, r, g) = fixture();
    let before = e.snapshot();
    let mut stale = g.clone();
    stale.expected_revision += 1;
    assert!(grasp::prepare(&e, &c, &r, &stale).is_err());
    let mut hidden = g.clone();
    hidden.object_id = "hidden".into();
    assert!(grasp::prepare(&e, &c, &r, &hidden).is_err());
    let mut invalid = g.clone();
    invalid.close_parameters.insert("position".into(), 30.0);
    assert!(grasp::prepare(&e, &c, &r, &invalid).is_err());
    let mut arm = g.clone();
    arm.open_action_id = "arm_joints".into();
    arm.open_parameters =
        BTreeMap::from([("u".into(), 120.0), ("v".into(), 0.0), ("w".into(), 120.0)]);
    assert!(grasp::prepare(&e, &c, &r, &arm).is_err());
    let preview = grasp::prepare(&e, &c, &r, &g).unwrap();
    assert!(
        grasp::screen(&preview, &BTreeMap::from([("a".into(), 0.0)]), |_| panic!(
            "must reject before probing"
        ))
        .is_err()
    );
    assert_eq!(e.snapshot(), before);
}

struct Forecast {
    time: f64,
    fault: bool,
    contacts: bool,
    calls: usize,
}
impl Physics for Forecast {
    fn step(&mut self, controls: &BTreeMap<String, f64>) -> Result<Feedback, Error> {
        self.time += 0.002;
        self.calls += 1;
        let mut observations = BTreeMap::from([(
            "max_penetration_mm".into(),
            if self.fault { 4.0 } else { 0.0 },
        )]);
        for name in ["jaw_a", "jaw_b", "payload"] {
            observations.insert(format!("body:{name}:x_mm"), 0.0);
        }
        if self.contacts {
            observations.insert("contact_pairs_complete".into(), 1.0);
            observations.insert("body_contact_pairs_complete".into(), 1.0);
            observations.insert("body_contact:[\"jaw_a\",\"payload\"]".into(), 1.0);
            observations.insert("body_contact:[\"jaw_b\",\"payload\"]".into(), 1.0);
        }
        Ok(Feedback {
            time_s: self.time,
            positions: controls.clone(),
            observations,
            fault: None,
            joints: vec![],
        })
    }
}
fn targets() -> BTreeMap<String, f64> {
    BTreeMap::from([("u".into(), 120.0), ("v".into(), 0.0), ("w".into(), 120.0)])
}
#[test]
fn slow_release_outlasting_the_preview_is_indeterminate() {
    use sha2::{Digest, Sha256};
    let (original, mut config, request, goal) = fixture();
    let mut package: Value = serde_json::from_str(include_str!(
        "../../../fixtures/grasp-gantry/machine-package.json"
    ))
    .unwrap();
    let opening = package["actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["action_id"] == "open_gripper")
        .unwrap()["targets"]
        .clone();
    let policy = json!({"maximum_force_n":15.0,"approach_rate_fraction":0.4,
        "unload_rate_fraction":0.000001,"penetration_stop_fraction":0.65,"opening_targets":opening});
    config["contact_control"] = json!({"close_gripper":policy});
    let action = package["actions"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|a| a["action_id"] == "close_gripper")
        .unwrap();
    action["completion"]["contact_control"] = policy;
    action["completion"]["timeout_s"] = json!(0.2);
    action["completion"]["dwell_s"] = json!(0.01);
    package["adapter"]["configuration_sha256"] = json!(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&config).unwrap())
    ));
    let execution = Execution::interactive(
        &package,
        &config,
        0.002,
        serde_json::from_value(original.snapshot()["feedback"].clone()).unwrap(),
        goal.epoch.clone(),
        request.scope.axes.clone(),
        config["interactive_actions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap().into())
            .collect(),
    )
    .unwrap();
    struct Empty(Forecast);
    impl Physics for Empty {
        fn step(&mut self, c: &BTreeMap<String, f64>) -> Result<Feedback, Error> {
            let mut f = self.0.step(c)?;
            f.observations.insert("contact_pairs_complete".into(), 1.0);
            f.observations
                .insert("body_contact_pairs_complete".into(), 1.0);
            Ok(f)
        }
    }
    let mut engine = Empty(Forecast {
        time: 0.0,
        fault: false,
        contacts: false,
        calls: 0,
    });
    let result = grasp::dynamic_preview(
        &execution,
        &config,
        &request,
        &goal,
        &targets(),
        &mut engine,
        &BTreeMap::new(),
    )
    .unwrap();
    // The live unload cap is longer than the isolated preview's time horizon.
    assert_eq!(result["status"], "preview_budget_exhausted");
    assert_eq!(result["stages"][2]["status"], "preview_budget_exhausted");
    assert!(result["stages"][2]["fault_diagnostic"].is_null());
    assert_eq!(execution.snapshot()["status"], "waiting_for_action");
}
#[test]
fn dynamic_uses_canonical_guard_and_preserves_authority() {
    let (e, c, r, g) = fixture();
    let before = e.snapshot();
    let mut engine = Forecast {
        time: 0.0,
        fault: true,
        contacts: false,
        calls: 0,
    };
    let result =
        grasp::dynamic_preview(&e, &c, &r, &g, &targets(), &mut engine, &BTreeMap::new()).unwrap();
    assert_eq!(result["status"], "predicted_physical_fault");
    assert_eq!(
        result["stages"][0]["fault_diagnostic"]["code"],
        "penetration_limit"
    );
    assert_eq!(
        result["stages"][0]["fault_diagnostic"]["sample_time_s"],
        0.002
    );
    assert_eq!(engine.calls, 1);
    assert_eq!(e.snapshot(), before);
    assert_eq!(e.snapshot()["status"], "waiting_for_action");
}
#[test]
fn explicit_jaw_forces_without_geometry_coverage_cannot_complete_closure() {
    struct Incomplete(Forecast);
    impl Physics for Incomplete {
        fn step(&mut self, controls: &BTreeMap<String, f64>) -> Result<Feedback, Error> {
            let mut f = self.0.step(controls)?;
            f.observations.remove("contact_pairs_complete");
            Ok(f)
        }
    }
    let (e, c, r, g) = fixture();
    let before = e.snapshot();
    let mut engine = Incomplete(Forecast {
        time: 0.0,
        fault: false,
        contacts: true,
        calls: 0,
    });
    let preview =
        grasp::dynamic_preview(&e, &c, &r, &g, &targets(), &mut engine, &BTreeMap::new()).unwrap();
    assert_eq!(preview["status"], "preview_action_not_completed");
    assert_eq!(preview["stages"][2]["status"], "timed_out");
    assert_eq!(e.snapshot(), before);
}

#[test]
fn dynamic_distinguishes_contact_timeout_and_budget() {
    let (e, c, r, g) = fixture();
    let before = e.snapshot();
    let mut engine = Forecast {
        time: 0.0,
        fault: false,
        contacts: true,
        calls: 0,
    };
    let success =
        grasp::dynamic_preview(&e, &c, &r, &g, &targets(), &mut engine, &BTreeMap::new()).unwrap();
    assert_eq!(success["status"], "completed_candidate_closure");
    assert_eq!(success["stages"][2]["target_contact_completed"], true);
    assert_eq!(success["dynamic_grasp_verified"], false);
    let mut engine = Forecast {
        time: 0.0,
        fault: false,
        contacts: false,
        calls: 0,
    };
    let timeout =
        grasp::dynamic_preview(&e, &c, &r, &g, &targets(), &mut engine, &BTreeMap::new()).unwrap();
    assert_eq!(timeout["status"], "preview_action_not_completed");
    assert_eq!(timeout["stages"][2]["status"], "timed_out");
    assert_eq!(e.snapshot(), before);
    // Long approach plus an unsuccessful closure consumes only the forecast budget.
    let mut engine = Forecast {
        time: 0.0,
        fault: false,
        contacts: false,
        calls: 0,
    };
    let far = BTreeMap::from([
        ("u".into(), 350.0),
        ("v".into(), 200.0),
        ("w".into(), 250.0),
    ]);
    let budget =
        grasp::dynamic_preview(&e, &c, &r, &g, &far, &mut engine, &BTreeMap::new()).unwrap();
    assert_eq!(budget["status"], "preview_budget_exhausted");
    assert!(budget["batches"].as_u64().unwrap() <= 750);
    assert!(budget["simulated_seconds"].as_f64().unwrap() <= 15.0);
    assert_eq!(e.snapshot(), before);
    let mut config = c.clone();
    config["cartesian"]["action_id"] = json!("not-authorized");
    assert!(grasp::dynamic_preview(
        &e,
        &config,
        &r,
        &g,
        &targets(),
        &mut engine,
        &BTreeMap::new()
    )
    .is_err());
}

#[test]
fn tiny_timestep_has_hard_step_bound_and_is_unknown_not_predicted_fault() {
    let (original, c, r, g) = fixture();
    let package: Value = serde_json::from_str(include_str!(
        "../../../fixtures/grasp-gantry/machine-package.json"
    ))
    .unwrap();
    let feedback: Feedback =
        serde_json::from_value(original.snapshot()["feedback"].clone()).unwrap();
    let e = Execution::interactive(
        &package,
        &c,
        0.000001,
        feedback.clone(),
        g.epoch.clone(),
        r.scope.axes.clone(),
        c["interactive_actions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().into())
            .collect(),
    )
    .unwrap();
    struct Tiny(Feedback, usize);
    impl Physics for Tiny {
        fn step(&mut self, controls: &BTreeMap<String, f64>) -> Result<Feedback, Error> {
            self.1 += 1;
            self.0.time_s += 0.000001;
            self.0.positions = controls.clone();
            Ok(self.0.clone())
        }
    }
    let before = e.snapshot();
    let mut physics = Tiny(feedback, 0);
    let result =
        grasp::dynamic_preview(&e, &c, &r, &g, &targets(), &mut physics, &BTreeMap::new()).unwrap();
    assert_eq!(result["status"], "preview_budget_exhausted");
    assert_eq!(result["physics_steps"], 10000);
    assert_eq!(physics.1, 10000);
    assert!(result["stages"][0]["fault_diagnostic"].is_null());
    assert_eq!(e.snapshot(), before);
}
