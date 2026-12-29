use forma_core::{
    execution::{Execution, Feedback, Physics},
    observation::ObservationRequest,
    trajectory::{self, TrajectoryGoal},
    Error,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

struct Engine {
    feedback: Feedback,
    timestep: f64,
    samples: Vec<(f64, f64)>,
    missing: bool,
    hidden: bool,
    depth: f64,
    calls: usize,
}
impl Physics for Engine {
    fn step(&mut self, controls: &BTreeMap<String, f64>) -> Result<Feedback, Error> {
        let sample = self.samples.get(self.calls).copied();
        self.calls += 1;
        self.feedback.time_s += self.timestep;
        self.feedback.positions = controls.clone();
        if self.missing {
            self.feedback
                .observations
                .remove("penetration_pairs_complete");
        }
        let key = if self.hidden {
            r#"["secret-a","secret-b"]"#
        } else {
            r#"["floor","pad_a"]"#
        };
        let (force, depth) = sample.unwrap_or((2.0, self.depth));
        if depth > 0.0 {
            self.feedback
                .observations
                .insert(format!("contact:{key}"), force);
            self.feedback
                .observations
                .insert(format!("penetration_pair_mm:{key}"), depth);
            self.feedback
                .observations
                .insert("max_penetration_mm".into(), depth);
        }
        Ok(self.feedback.clone())
    }
}
fn fixture() -> (Execution, Value, ObservationRequest, TrajectoryGoal, Engine) {
    fixture_with(0.002, |_, _| {})
}
fn fixture_with(
    timestep: f64,
    setup: impl FnOnce(&mut Value, &mut Feedback),
) -> (Execution, Value, ObservationRequest, TrajectoryGoal, Engine) {
    let config: Value = serde_json::from_str(include_str!(
        "../../../fixtures/grasp-gantry/configuration.json"
    ))
    .unwrap();
    let mut package: Value = serde_json::from_str(include_str!(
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
    let mut feedback = Feedback {
        time_s: 0.0,
        positions,
        observations: BTreeMap::from([
            ("max_penetration_mm".into(), 0.0),
            ("body:jaw_a:x_mm".into(), 0.0),
            ("body:jaw_b:x_mm".into(), 0.0),
            ("body:payload:x_mm".into(), 220.0),
            ("contact_pairs_complete".into(), 1.0),
            ("penetration_pairs_complete".into(), 1.0),
        ]),
        fault: None,
        joints: vec![],
    };
    setup(&mut package, &mut feedback);
    let execution = Execution::interactive(
        &package,
        &config,
        timestep,
        feedback.clone(),
        request.identity.epoch.clone(),
        request.scope.axes.clone(),
        config["interactive_actions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().into())
            .collect(),
    )
    .unwrap();
    let action = package["actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["action_id"] == config["cartesian"]["action_id"])
        .unwrap();
    let parameters = action["parameter_axes"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| (k.clone(), feedback.positions[v.as_str().unwrap()]))
        .collect::<BTreeMap<_, _>>();
    let goal = TrajectoryGoal {
        epoch: request.identity.epoch.clone(),
        expected_revision: 0,
        action_id: action["action_id"].as_str().unwrap().into(),
        parameters,
        position_scene_m: None,
        tool_z_scene: None,
    };
    (
        execution,
        config,
        request,
        goal,
        Engine {
            feedback,
            timestep,
            samples: Vec::new(),
            missing: false,
            hidden: false,
            depth: 0.0,
            calls: 0,
        },
    )
}

#[test]
fn both_preview_limits_leave_the_receipt_unknown() {
    for (dt, steps) in [(0.0005, 10_000), (0.002, 7_500)] {
        let (e, c, r, g, mut p) = fixture_with(dt, |package, _| {
            package["actions"][0]["completion"]["dwell_s"] = json!(16.0);
            package["actions"][0]["completion"]["timeout_s"] = json!(20.0);
        });
        let before = e.snapshot();
        let result = trajectory::preview(&e, &c, &r, &g, None, &mut p, &BTreeMap::new()).unwrap();
        assert_eq!(p.calls, steps);
        assert_eq!(result["physics_steps"], steps);
        assert_eq!(result["status"], "preview_budget_exhausted");
        assert_eq!(result["receipt_status"], "unknown");
        assert!(result["fault_diagnostic"].is_null());
        assert_eq!(e.snapshot(), before);
    }
}

#[test]
fn support_force_peaks_count_before_and_after_the_first_overlap_increase() {
    for (early, late) in [(7.0, 3.0), (3.0, 7.0)] {
        let (e, c, r, g, mut p) = fixture_with(0.002, |_, f| {
            let pair = r#"["floor","pad_a"]"#;
            f.observations.insert(format!("contact:{pair}"), 1.0);
            f.observations
                .insert(format!("penetration_pair_mm:{pair}"), 0.2);
            f.observations.insert("max_penetration_mm".into(), 0.2);
        });
        p.samples = vec![(early, 0.1), (2.0, 0.3), (late, 0.1)];
        let result = trajectory::preview(&e, &c, &r, &g, None, &mut p, &BTreeMap::new()).unwrap();
        let change = &result["contact_changes"][0];
        assert_eq!(change["first_sample_s"], 0.004);
        assert_eq!(change["peak_sampled_force_n"], 7.0);
        assert_eq!(change["peak_sampled_penetration_mm"], 0.3);
    }
}
#[test]
fn clear_forecast_is_repeatable_and_live_scheduler_is_unchanged() {
    let (e, c, r, g, mut p) = fixture();
    let before = e.snapshot();
    let first = trajectory::preview(&e, &c, &r, &g, None, &mut p, &BTreeMap::new()).unwrap();
    let (_, _, _, _, mut again) = fixture();
    assert_eq!(
        first,
        trajectory::preview(&e, &c, &r, &g, None, &mut again, &BTreeMap::new()).unwrap()
    );
    assert_eq!(
        first["status"],
        "completed_without_observed_contact_changes"
    );
    assert_eq!(e.snapshot(), before);
    assert_eq!(first["physics_steps"], p.calls);
    assert_eq!(first["executed"], false);
    assert_eq!(first["preview_only"], true);
    assert_eq!(first["path_verified"], false);
    assert!(first["limitations"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v.as_str().is_some_and(|s| s.contains("discrete samples"))));
}
#[test]
fn actual_contact_keys_produce_scoped_evidence_and_missing_telemetry_is_unknown() {
    let (e, c, r, g, mut p) = fixture();
    p.depth = 0.5;
    let result = trajectory::preview(&e, &c, &r, &g, None, &mut p, &BTreeMap::new()).unwrap();
    assert_eq!(result["status"], "completed_with_contact_changes");
    assert_eq!(result["contact_changes"][0]["peak_sampled_force_n"], 2.0);
    assert_eq!(
        result["contact_changes"][0]["peak_sampled_penetration_mm"],
        0.5
    );
    let (_, _, _, _, mut p) = fixture();
    p.missing = true;
    assert_eq!(
        trajectory::preview(&e, &c, &r, &g, None, &mut p, &BTreeMap::new()).unwrap()["status"],
        "indeterminate_contact_telemetry"
    );
}
#[test]
fn hidden_fault_does_not_disclose_names_or_fault_live_execution() {
    let (e, c, r, g, mut p) = fixture();
    p.depth = 4.0;
    p.hidden = true;
    let before = e.snapshot();
    let result = trajectory::preview(&e, &c, &r, &g, None, &mut p, &BTreeMap::new()).unwrap();
    assert_eq!(result["status"], "predicted_physical_fault");
    assert_eq!(result["withheld_pair_count"], 1);
    assert!(!result.to_string().contains("secret-"));
    assert_eq!(e.snapshot(), before);
}
#[test]
fn stale_unauthorized_gripper_and_parameter_overrides_reject_before_physics() {
    let (e, c, r, g, mut p) = fixture();
    for edit in [
        json!({"expected_revision":1}),
        json!({"action_id":"not-authorized"}),
        json!({"action_id":"open_gripper","parameters":{}}),
        json!({"parameters":{"wrong":0}}),
    ] {
        let mut value = serde_json::to_value(&g).unwrap();
        for (k, v) in edit.as_object().unwrap() {
            value[k] = v.clone();
        }
        let goal = serde_json::from_value(value).unwrap();
        assert!(trajectory::preview(&e, &c, &r, &goal, None, &mut p, &BTreeMap::new()).is_err());
    }
    assert_eq!(p.calls, 0);
}
#[test]
fn existing_support_contact_is_not_automatically_a_new_collision() {
    let (e, c, r, g, mut p) = fixture();
    p.feedback
        .observations
        .insert("contact:[\"floor\",\"payload_geom\"]".into(), 0.25);
    // Rebuild the same scheduler with this support telemetry as its starting sample.
    let package: Value = serde_json::from_str(include_str!(
        "../../../fixtures/grasp-gantry/machine-package.json"
    ))
    .unwrap();
    let e = Execution::interactive(
        &package,
        &c,
        0.002,
        p.feedback.clone(),
        g.epoch.clone(),
        r.scope.axes.clone(),
        e.interactive_capabilities().unwrap()["actions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["action_id"].as_str().unwrap().into())
            .collect(),
    )
    .unwrap();
    assert_eq!(
        trajectory::preview(&e, &c, &r, &g, None, &mut p, &BTreeMap::new()).unwrap()["status"],
        "completed_without_observed_contact_changes"
    );
}

#[test]
fn planner_keeps_contact_and_unknown_results_advisory() {
    let (e, c, r, g, _) = fixture();
    let before = e.snapshot();
    for missing in [false, true] {
        let result = forma_core::planning::plan(&e, &c, &r, &g, None, &BTreeMap::new(), || {
            let (_, _, _, _, mut engine) = fixture();
            engine.depth = 0.2;
            engine.missing = missing;
            Ok(engine)
        })
        .unwrap();
        assert_eq!(
            result["status"],
            if missing {
                "no_plan_found"
            } else {
                "contact_review_required"
            }
        );
        assert!(result["next_action"].is_null());
        assert_eq!(before, e.snapshot());
    }
}

#[test]
fn planning_rejects_stale_and_unauthorized_requests_before_copying_physics() {
    let (e, c, r, mut g, _) = fixture();
    let check = |goal: &TrajectoryGoal| {
        forma_core::planning::plan::<Engine>(&e, &c, &r, goal, None, &BTreeMap::new(), || {
            panic!("invalid request reached physics")
        })
    };
    g.expected_revision += 1;
    assert!(check(&g).is_err());
    g.expected_revision -= 1;
    g.action_id = "open_gripper".into();
    assert!(check(&g).is_err());
}

#[test]
fn settled_support_requires_complete_still_samples_and_fresh_identity() {
    use forma_core::planning::settle;
    for (speed, missing, expected) in [
        (0.0, false, "settled"),
        (0.1, false, "settling_inconclusive"),
        (0.0, true, "settling_inconclusive"),
    ] {
        let (mut e, _, r, g, mut p) = fixture();
        p.missing = missing;
        p.depth = 0.1;
        for b in ["jaw_a", "jaw_b", "payload"] {
            let obs = &mut p.feedback.observations;
            obs.insert(format!("body:{b}:linear_speed_m_s"), speed);
            obs.insert(format!("body:{b}:angular_speed_rad_s"), 0.0);
        }
        let scope = &r.scope.geoms;
        assert!(settle(&mut e, "wrong", 0, scope, &mut p, |_| Ok(())).is_err());
        assert_eq!(p.calls, 0);
        let result = settle(&mut e, &g.epoch, 0, scope, &mut p, |_| Ok(())).unwrap();
        assert_eq!(result["status"], expected);
        assert_eq!(result["runtime_revision"], 500);
        assert_eq!(
            result["support_candidates"][0].is_array(),
            expected == "settled"
        );
        assert!(settle(&mut e, &g.epoch, 0, scope, &mut p, |_| Ok(())).is_err());
        assert_eq!(p.calls, 500);
    }
}

#[test]
fn initialization_bounds_work_and_preserves_terminal_guards() {
    use forma_core::planning::settle;
    for dt in [0.000001, 0.002] {
        let (mut e, _, r, g, mut p) = fixture_with(dt, |_, _| {});
        p.depth = 4.0;
        let result = settle(&mut e, &g.epoch, 0, &r.scope.geoms, &mut p, |_| Ok(()));
        assert!(result.is_err());
        if dt < 0.0001 {
            assert_eq!(p.calls, 0);
        } else {
            assert_eq!(p.calls, 1);
            assert_eq!(e.snapshot()["status"], "faulted");
        }
    }
}

#[test]
fn initially_loaded_contact_requires_review_after_unloading_and_recontact() {
    let (e, c, r, g, mut p) = fixture_with(0.002, |_, f| {
        let key = r#"["floor","pad_a"]"#;
        f.observations.insert(format!("contact:{key}"), 2.0);
        f.observations
            .insert(format!("penetration_pair_mm:{key}"), 0.2);
    });
    p.samples = vec![(0.0, 0.1), (1.0, 0.1)];
    let result = trajectory::preview(&e, &c, &r, &g, None, &mut p, &BTreeMap::new()).unwrap();
    assert_eq!(result["status"], "completed_with_contact_changes");
    assert_eq!(result["contact_changes"][0]["first_sample_s"], 0.004);
}
