//! Runtime commits use continuous evidence, including for moves with two clear endpoints.
use forma_core::{
    edit::{Command, Editor, Operation},
    execution::{guarded::GuardedExecution, Execution, Feedback, Physics},
    non_penetration::sweep::{Decision, SweepRequest},
    Error, Scene, Transform, SCHEMA_VERSION,
};
use serde_json::{from_value, json, Value};
use std::collections::BTreeMap;

fn plate() -> (Scene, SweepRequest) {
    let input: Value = serde_json::from_str(include_str!(
        "../../../fixtures/non-penetration/rotating-plate.json"
    ))
    .unwrap();
    (
        from_value(input["scene"].clone()).unwrap(),
        from_value(input["request"].clone()).unwrap(),
    )
}

#[test]
fn rotating_arm_commits_only_the_rechecked_prefix_and_resumes_from_that_pose() {
    let (mut scene, mut turn) = plate();
    let original = scene.clone();
    let preview = scene.preview_motion(&turn).unwrap();
    assert_eq!(scene, original);
    let applied = scene.advance_motion(&turn).unwrap();
    assert_eq!(json!(applied), json!(preview));
    assert_eq!(applied.sweep.decision, Decision::Blocked);
    assert!(applied.recheck.unwrap().path_verified);
    let u = applied.accepted_fraction;
    assert_eq!(u, applied.sweep.safe_fraction);
    assert!((0.2203326066435 - 1e-5..=0.2203326066435).contains(&u));
    let angle = scene.instances[0].transform.rotation_xyz_deg[2];
    assert_eq!(angle, -30. + 60. * u);
    let t = angle.to_radians();
    assert!(295. - 300. * t.cos() - 20. * t.sin().abs() >= 2.);
    let held = scene.clone();
    turn.scene_revision = scene.revision;
    for _ in 0..3 {
        assert_eq!(scene.advance_motion(&turn).unwrap().accepted_fraction, 0.);
        assert_eq!(scene, held);
    }
    let mut withdrawal = turn.clone();
    withdrawal.frames[0].id = scene.instances[1].id.clone();
    withdrawal.frames[0].end = Transform {
        translation_m: [0.015, 0., 0.],
        ..Default::default()
    };
    assert_eq!(
        scene.advance_motion(&withdrawal).unwrap().accepted_fraction,
        1.
    );
    assert_eq!(scene.instances[0], held.instances[0]);
    turn.scene_revision = scene.revision;
    assert_eq!(scene.advance_motion(&turn).unwrap().accepted_fraction, 1.);
    assert_eq!(scene.instances[0].transform, turn.frames[0].end);
    assert_eq!(scene.revision, original.revision + 3);
}

#[test]
fn exhaustion_during_either_verification_and_overflow_publish_nothing() {
    let (mut scene, mut turn) = plate();
    let original = scene.clone();
    turn.max_queries = scene.verify_sweep(&turn).unwrap().stats.queries;
    let blocked = scene.advance_motion(&turn).unwrap();
    assert_eq!(blocked.sweep.decision, Decision::Blocked);
    assert_eq!(blocked.recheck.unwrap().decision, Decision::Unresolved);
    assert_eq!(blocked.accepted_fraction, 0.);
    assert_eq!(scene, original);
    turn.max_queries = 0;
    let uncertain = scene.advance_motion(&turn).unwrap();
    assert_eq!(uncertain.sweep.decision, Decision::Unresolved);
    assert_eq!(uncertain.accepted_fraction, 0.);
    assert_eq!(scene, original);
    scene.revision = u64::MAX;
    turn.scene_revision = scene.revision;
    turn.max_queries = 250_000;
    let before = scene.clone();
    assert_eq!(
        scene.advance_motion(&turn).unwrap_err().code,
        "NON_PENETRATION_UNRESOLVED"
    );
    assert_eq!(scene, before);
}

#[test]
fn only_committed_motion_breaks_undo_history_and_receipts_survive() {
    let (scene, mut turn) = plate();
    let edit = Command {
        scene_id: scene.id.clone(),
        command_id: "withdraw".into(),
        schema_version: SCHEMA_VERSION.into(),
        expected_scene_revision: scene.revision,
        action: Operation::SetInstanceTransform {
            instance_id: scene.instances[1].id.clone(),
            transform: Transform {
                translation_m: [0.0075, 0., 0.],
                ..Default::default()
            },
        },
    };
    let mut editor = Editor::new(scene).unwrap();
    let receipt = editor.apply(edit.clone()).unwrap();
    turn.scene_revision = editor.scene().revision;
    editor.set_simulation_active(true);
    assert_eq!(
        editor.advance_motion(&turn).unwrap_err().code,
        "SIMULATION_ACTIVE"
    );
    editor.set_simulation_active(false);
    turn.max_queries = 0;
    assert_eq!(editor.advance_motion(&turn).unwrap().accepted_fraction, 0.);
    assert!(editor.capabilities().can_undo);
    turn.max_queries = 250_000;
    assert!(editor.advance_motion(&turn).unwrap().accepted_fraction > 0.);
    assert!(!editor.capabilities().can_undo);
    let stopped = editor.scene().clone();
    assert_eq!(editor.apply(edit).unwrap(), receipt);
    assert_eq!(*editor.scene(), stopped);
}

fn guard() -> Value {
    serde_json::from_str(include_str!(
        "../../../fixtures/non-penetration/guarded-slide.json"
    ))
    .unwrap()
}

fn sample(mm: f64, time_s: f64) -> Feedback {
    Feedback {
        time_s,
        positions: BTreeMap::from([("slide".into(), mm)]),
        observations: BTreeMap::from([("max_penetration_mm".into(), 0.)]),
        fault: None,
        joints: vec![],
    }
}

struct Scratch(Feedback);
impl Physics for Scratch {
    fn step(&mut self, _controls: &BTreeMap<String, f64>) -> Result<Feedback, Error> {
        Ok(self.0.clone())
    }
}

fn bind(guard: Value) -> Result<GuardedExecution, Error> {
    let config = serde_json::from_str(include_str!(
        "../../../fixtures/runtime-slide/configuration.json"
    ))
    .unwrap();
    let task =
        serde_json::from_str(include_str!("../../../fixtures/runtime-slide/task.json")).unwrap();
    let package = serde_json::from_str(include_str!(
        "../../../fixtures/runtime-slide/machine-package.json"
    ))
    .unwrap();
    GuardedExecution::start(
        &package,
        &task,
        &config,
        0.002,
        sample(0., 0.),
        from_value(guard).unwrap(),
    )
}

#[test]
fn restore_rechecks_the_destination_even_after_a_successful_decode() {
    let fresh = bind(guard()).unwrap();
    let measured = sample(1., 0.002);
    let advanced = fresh
        .trial_tick(&mut Scratch(measured.clone()))
        .unwrap()
        .1
        .unwrap();
    let text = advanced.checkpoint(vec![0.002, 0.001]).unwrap();
    let mut reversed = guard();
    reversed["bindings"][0]["reversed"] = json!(true);
    let mut different_gap = guard();
    different_gap["scene"]["non_penetration"]["rules"][0]["required_gap_mm"] = json!(3.);

    for destination in [
        bind(reversed).unwrap(),
        bind(different_gap).unwrap(),
        advanced,
    ] {
        let before = destination.snapshot();
        assert!(destination.read_checkpoint(&text).is_err());
        let decoded = fresh.read_checkpoint(&text).unwrap();
        assert!(destination.restore(decoded, measured.clone()).is_err());
        assert_eq!(destination.snapshot(), before);
    }
}

#[test]
fn restart_recovers_the_withdrawn_plate_only_with_matching_engine_feedback() {
    let fresh = bind(guard()).unwrap();
    let measured = sample(1., 0.002);
    let mut run = fresh
        .trial_tick(&mut Scratch(measured.clone()))
        .unwrap()
        .1
        .unwrap();
    let mut next = Scratch(sample(40., 0.004));
    let (blocked, _) = run.trial_tick(&mut next).unwrap();
    assert_eq!(blocked.sweep.decision, Decision::Blocked);
    let withdrawal = from_value(json!({
        "scene_revision":1, "interpolation":"linear_xyz",
        "frames":[{"id":"plate", "end":{"translation_m":[0.075,0.,0.],"rotation_xyz_deg":[0.,0.,0.]}}]
    })).unwrap();
    assert_eq!(
        run.move_obstacle(&withdrawal).unwrap().accepted_fraction,
        1.
    );
    let text = run.checkpoint(vec![0.002, 0.001]).unwrap();

    let before = fresh.snapshot();
    let decoded = fresh.read_checkpoint(&text).unwrap();
    assert!(fresh.restore(decoded, sample(2., 0.002)).is_err());
    assert_eq!(fresh.snapshot(), before);

    let decoded = fresh.read_checkpoint(&text).unwrap();
    let resumed = fresh.restore(decoded, measured).unwrap();
    assert_eq!(resumed.snapshot(), run.snapshot());
    let uninterrupted = run.trial_tick(&mut next).unwrap().1.unwrap();
    let replayed = resumed.trial_tick(&mut next).unwrap().1.unwrap();
    assert_eq!(replayed.snapshot(), uninterrupted.snapshot());
}

#[test]
fn a_whole_tick_rejects_tunneling_and_invalid_samples_without_consuming_the_clock() {
    let run = bind(guard()).unwrap();
    let before = run.snapshot();
    assert_eq!(before["accepted_tick"], 0);
    // A thin obstacle between two clear poses. The solver reported zero penetration.
    let (report, candidate) = run.trial_tick(&mut Scratch(sample(40., 0.002))).unwrap();
    assert!(!report.accepted && candidate.is_none());
    assert_eq!(report.sweep.decision, Decision::Blocked);
    assert!(report.sweep.safe_fraction > 0.);
    assert_eq!(report.resulting_revision, 0);
    assert!(run.trial_tick(&mut Scratch(sample(1., 0.004))).is_err());
    let mut bad = sample(1., 0.002);
    bad.fault = Some("solver warning".into());
    assert!(run.trial_tick(&mut Scratch(bad)).is_err());
    assert_eq!(run.snapshot(), before);
    let (_, candidate) = run.trial_tick(&mut Scratch(sample(1., 0.002))).unwrap();
    let accepted = candidate.unwrap().snapshot();
    assert_eq!(
        accepted["scene"]["instances"][0]["transform"]["translation_m"][0],
        0.001
    );
    assert_eq!(accepted["accepted_tick"], 1);
    assert_eq!(accepted["execution"]["tick"], accepted["accepted_tick"]);
    assert_eq!(accepted["execution"]["feedback"]["time_s"], 0.002);
    assert_eq!(run.snapshot(), before);
}

#[test]
fn uncertain_ticks_and_obstacle_edits_cannot_bypass_protection() {
    let mut input = guard();
    input["max_queries"] = json!(0);
    let mut run = bind(input).unwrap();
    let before = run.snapshot();
    let (report, candidate) = run.trial_tick(&mut Scratch(sample(40., 0.002))).unwrap();
    assert_eq!(report.sweep.decision, Decision::Unresolved);
    assert!(candidate.is_none());
    let mut request: SweepRequest = from_value(json!({
        "scene_revision":0,"interpolation":"linear_xyz","frames":[{"id":"base",
        "end":{"translation_m":[0.04,0.,0.],"rotation_xyz_deg":[0.,0.,0.]}}]
    }))
    .unwrap();
    assert!(run.move_obstacle(&request).is_err());
    request.frames[0].id = "plate".into();
    request.frames[0].end.translation_m[0] = -0.025;
    assert_eq!(
        run.move_obstacle(&request).unwrap().sweep.decision,
        Decision::Unresolved
    );
    assert_eq!(run.snapshot(), before);
}

#[test]
fn incomplete_or_conflicting_calibration_and_a_bad_initial_fit_fail_closed() {
    for bindings in [
        json!([]),
        json!([guard()["bindings"][0], guard()["bindings"][0]]),
        json!([{"axis_id":"slide","frame_id":"base","channel":"rotation_z"}]),
        json!([{"axis_id":"slide","frame_id":"missing","channel":"translation_x"}]),
    ] {
        let mut g = guard();
        g["bindings"] = bindings;
        assert!(bind(g).is_err());
    }
    let mut g = guard();
    g["scene"]["instances"][1]["transform"]["translation_m"][0] = json!(0.);
    assert!(matches!(bind(g),Err(e) if e.code=="NON_PENETRATION"));
}

#[test]
fn unresolved_clearance_on_the_completion_tick_cannot_earn_a_receipt_or_lose_the_dwell() {
    let mut g = guard();
    // A measured x of 40.05 mm satisfies the task's 0.1 mm tolerance but
    // violates the plate clearance. Up to 40.02 mm is permitted here.
    g["scene"]["instances"][1]["transform"]["translation_m"][0] = json!(0.05302);
    let mut run = bind(g).unwrap();
    let mut time = 0.;
    for _ in 0..300 {
        time += 0.002;
        let next = run
            .trial_tick(&mut Scratch(sample(40., time)))
            .unwrap()
            .1
            .unwrap();
        let completed = next.snapshot();
        if completed["execution"]["status"] != "completed" {
            run = next;
            continue;
        }
        // The 0.05 mm move spans only 0.0000005 mm per CCD bracket, less
        // than the numerical guard. This cannot prove a first-limit bracket.
        // Neither trial may publish the scheduler's tentative completion.
        let before = run.snapshot();
        assert_eq!(before["execution"]["receipts"], json!([]));
        for _ in 0..2 {
            let (report, candidate) = run.trial_tick(&mut Scratch(sample(40.05, time))).unwrap();
            assert_eq!(report.sweep.decision, Decision::Unresolved);
            assert_eq!(report.sweep.safe_fraction, 0.);
            assert!(candidate.is_none());
            assert_eq!(run.snapshot(), before);
        }
        let withdrawal = from_value(json!({
            "scene_revision":before["scene"]["revision"], "interpolation":"linear_xyz",
            "frames":[{"id":"plate", "end":{"translation_m":[0.075,0.,0.],"rotation_xyz_deg":[0.,0.,0.]}}]
        })).unwrap();
        assert_eq!(
            run.move_obstacle(&withdrawal).unwrap().accepted_fraction,
            1.
        );
        let resumed = run
            .trial_tick(&mut Scratch(sample(40.05, time)))
            .unwrap()
            .1
            .unwrap();
        let final_state = resumed.snapshot();
        assert_eq!(final_state["execution"]["status"], "completed");
        assert_eq!(final_state["execution"]["feedback"]["time_s"], time);
        assert_eq!(
            final_state["execution"]["receipts"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert!(resumed
            .trial_tick(&mut Scratch(sample(40.05, time + 0.002)))
            .is_err());
        assert_eq!(resumed.snapshot(), final_state);
        return;
    }
    panic!("The control task failed to complete");
}

#[test]
fn an_interactive_observation_cannot_silently_drop_the_guard() {
    let mut request: forma_core::observation::ObservationRequest = serde_json::from_str(
        include_str!("../../../fixtures/grasp-gantry/observation.json"),
    )
    .unwrap();
    request.scene = from_value(guard()["scene"].clone()).unwrap();
    let result =
        Execution::for_observation(&Value::Null, &Value::Null, 0.002, sample(0., 0.), &request);
    assert!(matches!(result, Err(e) if e.code=="NON_PENETRATION_BINDING"));
}

#[test]
fn a_renormalized_retry_cannot_publish_submicron_plate_drift() {
    let mut scene: Scene = from_value(guard()["scene"].clone()).unwrap();
    let mut approach: SweepRequest = from_value(json!({
        "scene_revision":0,"interpolation":"linear_xyz","frames":[{"id":"base",
        "end":{"translation_m":[0.01275,0.,0.],"rotation_xyz_deg":[0.,0.,0.]}}]
    }))
    .unwrap();
    let stop = scene.advance_motion(&approach).unwrap();
    assert!(stop.accepted_fraction > 0.94 && stop.accepted_fraction < 1.);
    let held = scene.clone();
    approach.scene_revision = scene.revision;
    let retry = scene.advance_motion(&approach).unwrap();
    assert!(retry.sweep.safe_fraction > 2e-5);
    assert_eq!(retry.accepted_fraction, 0.);
    assert_eq!(scene, held);
    approach.frames[0].end.translation_m[0] = scene.instances[0].transform.translation_m[0] - 5e-7;
    assert_eq!(
        scene.advance_motion(&approach).unwrap().accepted_fraction,
        1.
    );
}
