//! Negative tests use a stationary plant. Both complete assemblies are
//! exercised against actual MuJoCo by the installed-project comparison.
use super::*;

struct Stationary(Feedback);
impl Physics for Stationary {
    fn step(&mut self, _: &Map) -> Result<Feedback, Error> {
        self.0.time_s += 0.002;
        Ok(self.0.clone())
    }
}

fn fixture(change: impl FnOnce(&mut Value)) -> Result<(Execution, Stationary), Error> {
    let mut config: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/projects126/locator/configuration.json"
    ))
    .unwrap();
    let mut package: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/projects126/locator/machine-package.json"
    ))
    .unwrap();
    let mut request: ObservationRequest = serde_json::from_str(include_str!(
        "../../../../../fixtures/projects126/locator/observation.json"
    ))
    .unwrap();
    change(&mut config);
    let pin = format!("{:x}", Sha256::digest(serde_json::to_vec(&config).unwrap()));
    package["adapter"]["configuration_sha256"] = json!(pin);
    request.identity.configuration_sha256 = pin;
    let mut observations = Map::from([
        ("max_penetration_mm".into(), 0.),
        ("body_contact_pairs_complete".into(), 1.),
        ("contact_pairs_complete".into(), 1.),
        ("body:jaw_a:x_mm".into(), 110.),
        ("body:jaw_b:x_mm".into(), 130.),
    ]);
    for (name, point) in [
        ("body:bed", [245., 0., 3.]),
        ("body:stop-A", [130., 108., 26.]),
        ("body:stop-B", [130., -108., 26.]),
        ("body:blank", [245., 0., 22.]),
        ("site:working_point", [120., 0., 120.]),
    ] {
        for (axis, n) in ["x", "y", "z"].into_iter().zip(point) {
            observations.insert(format!("{name}:{axis}_mm"), n);
        }
    }
    let positions = config["definition"]["axes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| {
            (
                a["axis_id"].as_str().unwrap().into(),
                a["neutral"].as_f64().unwrap(),
            )
        })
        .collect();
    let world = Stationary(Feedback {
        time_s: 0.,
        positions,
        observations,
        fault: None,
        joints: vec![],
    });
    let run = Execution::for_observation(&package, &config, 0.002, world.0.clone(), &request)?;
    Ok((run, world))
}

#[test]
fn reject_even_late_invalid_instructions_and_swapped_axes_before_start() {
    fixture(|_| {}).unwrap();
    for step in [
        json!({"wait_s":0.001}),
        json!({"wait_s":2.01}),
        json!({"move_scene_m":[9,0,0]}),
        json!({"gripper":{"action_id":"arm_joints","parameters":{"u":120,"v":0,"w":120}}}),
        json!({"verdict":"passed"}),
    ] {
        assert!(fixture(|c| c["live_program"]["steps"][22] = step).is_err());
    }
    assert!(fixture(|c| c["cartesian"]["axes"] = json!(["v", "u", "w"])).is_err());
    assert!(fixture(|c| c["live_program"]["protocol"] = json!("unverified")).is_err());
}

#[test]
fn a_completed_wait_cannot_credit_a_proof_load_or_allow_another_writer() {
    let (mut run, mut engine) =
        fixture(|c| c["live_program"]["steps"] = json!([{"wait_s":0.2}])).unwrap();
    assert!(run.wait(0.02, &mut engine).is_err());
    run.start_program().unwrap();
    assert!(run.start_program().is_err());
    run.advance_live(99, &mut engine).unwrap();
    run.pause();
    assert_eq!(run.snapshot()["tick"], 99);
    run.start().unwrap();
    assert_eq!(run.runtime_revision(), Some(101));
    assert!(run.snapshot()["program"]["verdict"].is_null());
    run.advance_live(2, &mut engine).unwrap();
    let state = run.snapshot();
    assert_eq!(state["tick"], 100);
    assert_eq!(state["program"]["step"], 1);
    assert_eq!(state["program"]["status"], "inconclusive");
    assert!(run.wait(0.02, &mut engine).is_err());
    assert!(run
        .dispatch(ActionRequest {
            epoch: "gantry".into(),
            request_id: "external".into(),
            expected_revision: 102,
            action_id: "open_gripper".into(),
            parameters: Map::new()
        })
        .is_err());
    assert_eq!(run.snapshot(), state);
}

#[test]
fn stale_or_missing_interior_samples_invalidate_the_entire_protocol() {
    for stale in [false, true] {
        let (mut run, mut engine) =
            fixture(|c| c["live_program"]["steps"] = json!([{"wait_s":0.2}])).unwrap();
        run.start_program().unwrap();
        run.advance_live(90, &mut engine).unwrap();
        let frames = &mut run
            .interactive
            .as_mut()
            .unwrap()
            .program
            .as_mut()
            .unwrap()
            .frames;
        if stale {
            frames[4].identity.runtime_revision = frames[3].identity.runtime_revision;
        } else {
            frames.remove(4);
        }
        run.advance_live(10, &mut engine).unwrap();
        let verdict = run.snapshot()["program"]["verdict"].clone();
        assert_eq!(verdict["status"], "inconclusive");
        assert_eq!(
            verdict["error"],
            "Missing, stale or mismatched locator observation"
        );
    }
}
