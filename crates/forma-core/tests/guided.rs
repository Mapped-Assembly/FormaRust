//! Deterministic checks for the guided model boundary. No inference provider needed.
use forma_core::guided::{Outcome, Run};
use serde_json::{json, Value};

fn pending() -> Run {
    let mut run = Run::legacy(
        "abc",
        "Passive steel plate. Width: 35 mm. Height: 20 mm. Thickness: 2 mm.",
        3,
    )
    .unwrap();
    for value in [
        json!({"domain":"mechanical","reason":"Passive part"}),
        json!({"context":{"scope":"plate","geometric_requirements":["35 mm","20 mm","2 mm"],"loads":["unknown"],"manufacturing_constraints":["unknown"]}}),
    ] {
        let id = run.begin("local").unwrap();
        run.finish(&id, Outcome::Answer(value)).unwrap();
    }
    assert_eq!(run.turn()["next_action"]["kind"], "author_artifact");
    run
}

fn valid() -> Value {
    json!({"parts":[{"part_definition_id":"p","dimensions_mm":{"width":35,"height":20,"thickness":2},"material":"steel"}],
        "components":[{"object_id":"one","ref_des":"P1","part_definition_id":"p"}]})
}

#[test]
fn crash_then_repair_only_current_action() {
    let mut run = pending();
    let before = run.turn();
    let lost = run.begin("local").unwrap();
    let mut run = Run::restore(&run.turn()).unwrap();
    assert!(run.begin("local").is_err());
    run.finish(&lost, Outcome::Interrupted).unwrap();
    assert!(run.model_feedback().is_empty());
    let retry = run.begin("local").unwrap();
    assert_ne!(lost, retry);
    let mut broken = valid();
    broken["components"][0]["part_definition_id"] = json!("absent");
    run.finish(&retry, Outcome::Answer(broken)).unwrap();
    assert_eq!(run.model_feedback().len(), 1);
    let pending = run.turn();
    assert_eq!(pending["accepted"], before["accepted"]);
    assert_eq!(
        pending["next_action"]["action_id"],
        before["next_action"]["action_id"]
    );
    assert_eq!(pending["remaining_attempts"], 1);
    assert!(pending["next_action"]["findings"][1]
        .as_str()
        .unwrap()
        .contains("part_definition_id"));
    let mut resumed = Run::restore(&pending).unwrap();
    let mut answer = pending["submission_template"].clone();
    answer["response"] = valid();
    resumed.submit(&answer).unwrap();
    let result = resumed.turn();
    assert_eq!(result["result"]["artifact"]["parts"], valid()["parts"]);
    assert_eq!(result["status"], "completed");
    assert_eq!(result["result"]["status"], "partial");
    resumed.submit(&answer).unwrap();
    assert_eq!(resumed.turn(), result);
    answer["response"] = json!({});
    assert!(resumed.submit(&answer).is_err());
    assert!(resumed.finish(&lost, Outcome::Answer(valid())).is_err());
    assert!(resumed.begin("local").is_err());
}

#[test]
fn exhaustion_survives_restart() {
    let mut run = pending();
    for event in [
        Outcome::Malformed,
        Outcome::Unavailable,
        Outcome::Interrupted,
    ] {
        let id = run.begin("local").unwrap();
        run.finish(&id, event).unwrap();
        run = Run::restore(&run.turn()).unwrap();
    }
    assert_eq!(run.turn()["status"], "exhausted");
    assert_eq!(run.turn()["accepted"].as_array().unwrap().len(), 2);
    assert!(run.begin("local").is_err());
}

#[test]
fn reject_corruption_and_recompute_untrusted_views() {
    let original = pending().turn();
    let mut altered = original.clone();
    altered["next_action"] = json!(null);
    altered["result"] = json!({"status":"succeeded"});
    assert_eq!(Run::restore(&altered).unwrap().turn(), original);
    altered["continuation"]["state"]["max_attempts"] = json!(9);
    assert!(Run::restore(&altered).is_err());
}

#[test]
fn reject_invented_fields_and_unusable_designs() {
    for (key, value) in [
        ("material", json!("copy the prompt")),
        (
            "dimensions_mm",
            json!({"width":-1,"height":20,"thickness":2}),
        ),
        ("measured", json!(true)),
    ] {
        let mut run = pending();
        let mut answer = valid();
        answer["parts"][0][key] = value;
        let id = run.begin("local").unwrap();
        run.finish(&id, Outcome::Answer(answer)).unwrap();
        assert!(!run.completed());
    }
}

#[test]
fn reject_swapped_axes_even_when_both_numbers_are_in_the_brief() {
    let mut run = pending();
    let mut swapped = valid();
    swapped["parts"][0]["dimensions_mm"] = json!({"width":20,"height":35,"thickness":2});
    let id = run.begin("local").unwrap();
    run.finish(&id, Outcome::Answer(swapped)).unwrap();
    assert!(run.turn()["next_action"]["findings"][0]
        .as_str()
        .unwrap()
        .contains("width"));
}

#[test]
fn absent_dimensions_do_not_prompt_for_guesses() {
    let mut run = Run::legacy("missing", "Design a mounting plate", 3).unwrap();
    let id = run.begin("local").unwrap();
    run.finish(
        &id,
        Outcome::Answer(json!({"domain":"mechanical","reason":"Plate"})),
    )
    .unwrap();
    assert_eq!(run.turn()["result"]["status"], "partial");
    assert!(run.begin("local").is_err());
}
