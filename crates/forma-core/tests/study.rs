//! Independent study checkpoint reconstruction, closed inputs and control cases.
use forma_core::{archive, execution::live::Files, live_checkpoint::LiveCheckpoint, study::Study};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

const SCHEMA: &str = "forma.scene-package/2";

fn fixture() -> Files {
    let mut files = Files::new();
    for (name, data) in [
        (
            "project.json",
            include_str!("../../../fixtures/projects126/moisture/project.json"),
        ),
        (
            "retention.json",
            include_str!("../../../fixtures/projects126/moisture/retention.json"),
        ),
        (
            "scene.json",
            include_str!("../../../fixtures/projects126/moisture/scene.json"),
        ),
    ] {
        files.insert(name.into(), data.as_bytes().to_vec());
    }
    files
}

fn change(files: &mut Files, key: &str, edit: impl FnOnce(&mut Value)) {
    let mut value = serde_json::from_slice(&files[key]).unwrap();
    edit(&mut value);
    files.insert(key.to_owned(), serde_json::to_vec(&value).unwrap());
}

fn repin(files: &mut Files, key: &str) {
    let digest = format!("{:x}", Sha256::digest(&files[key]));
    change(files, "project.json", |project| {
        project["inputs_sha256"][key] = json!(digest)
    });
}

#[test]
fn reopening_every_boundary_preserves_inputs_clock_and_final_bytes() {
    let inputs = fixture();
    let mut study = Study::new(inputs.clone()).unwrap();
    let mut continuous = Study::new(inputs.clone()).unwrap();
    continuous.advance(u64::MAX).unwrap();
    for day in 0..=7 {
        let state = study.snapshot();
        assert_eq!(state["profile"], "eco-retention/1");
        assert_eq!(state["engine"], "EcoIR");
        assert_eq!(state["target"]["scenario"], "nominal");
        assert_eq!(state["target"]["instance_id"], "bed-1-1-medium");
        assert_eq!(state["tick"], day);
        assert_eq!(state["runtime_revision"], day);
        assert_eq!(state["feedback"]["time_s"], day * 86_400);
        assert_eq!(state["study"]["tick"], day);
        if day < 7 {
            assert_eq!(state["status"], "running");
            assert_eq!(state.get("accepted"), Some(&Value::Null));
            assert_eq!(state.get("result"), Some(&Value::Null));
        } else {
            assert_eq!(state["status"], "waiting_for_action");
            assert_eq!(state["accepted"], true);
            assert_eq!(state["result"]["schema_id"], "forma.eco-result/1");
        }
        let saved = study.save().unwrap();
        let (originals, checkpoint) = LiveCheckpoint::read(&saved, true).unwrap();
        assert_eq!(originals, inputs);
        let LiveCheckpoint::Study(resumed) = checkpoint else {
            panic!("study reopened as a machine")
        };
        study = *resumed;
        assert_eq!(study.snapshot(), state);
        assert_eq!(study.save().unwrap(), saved);
        study.advance(1).unwrap();
    }
    assert_eq!(study.save().unwrap(), continuous.save().unwrap());
}

#[test]
fn selecting_an_adverse_case_changes_the_decision_without_changing_the_evidence() {
    let mut nominal = Study::new(fixture()).unwrap();
    nominal.advance(7).unwrap();
    let result = &nominal.snapshot()["result"];
    // Terminal gains from #124's original paired EcoIR evaluation.
    let cases = [
        ("nominal", 46.533970125712614),
        ("less-evaporation", 61.250850447969924),
        ("more-evaporation", 17.493158369430233),
        ("rain-exclusion", -13.645510678691267),
        ("transparent-control", 0.0),
    ];
    for (i, (id, gain)) in cases.iter().enumerate() {
        let mut files = fixture();
        change(&mut files, "project.json", |p| p["scenario"] = json!(id));
        let mut study = Study::new(files).unwrap();
        study.advance(7).unwrap();
        let state = study.snapshot();
        assert_eq!(state["study"]["scenarios"][i]["retention_delta_l"], *gain);
        assert_eq!(state["accepted"], *gain >= 20.);
        assert_eq!(state["result"], *result);
    }
}

#[test]
fn repinned_transmission_recomputes_the_same_named_case_and_invalidates_old_evidence() {
    let mut original = Study::new(fixture()).unwrap();
    original.advance(7).unwrap();
    let mut files = archive::decode(&original.save().unwrap(), SCHEMA).unwrap();
    change(&mut files, "retention.json", |doc| {
        doc["model"]["parameters"]["covers"][0]["evaporation_transmission_fraction"] = json!(1.);
    });
    repin(&mut files, "retention.json");
    assert!(Study::from_files(&files).is_err());
    files.remove("run.json");
    let mut changed = Study::new(files).unwrap();
    changed.advance(7).unwrap();
    let state = changed.snapshot();
    let nominal = &state["study"]["scenarios"][0];
    assert_eq!(nominal["id"], "nominal");
    assert_eq!(nominal["uncovered"], nominal["covered"]);
    assert_eq!(nominal["retention_delta_l"], 0.);
    assert_eq!(state["accepted"], false);
    let files = archive::decode(&changed.save().unwrap(), SCHEMA).unwrap();
    assert_eq!(Study::from_files(&files).unwrap().snapshot(), state);
}

#[test]
fn study_rejects_bad_contracts_and_stale_or_private_inputs() {
    for (field, value) in [
        ("schema_id", json!("forma.workcell-project/2")),
        ("acceptance", json!("settled_motion")),
        ("requires", json!(["evaluateEco"])),
        ("requires", json!(["eco.retention", "factory"])),
        ("scenario", json!("unknown")),
        ("accepted", json!(true)),
    ] {
        let mut files = fixture();
        change(&mut files, "project.json", |p| p[field] = value);
        assert!(Study::new(files).is_err(), "{field}");
    }
    let mut files = fixture();
    files.insert("result.json".into(), b"{}".to_vec());
    assert!(Study::new(files).is_err());
    for key in ["scene.json", "retention.json"] {
        let mut files = fixture();
        files.get_mut(key).unwrap().push(b' ');
        assert!(Study::new(files).is_err());
    }
    let mut files = fixture();
    change(&mut files, "scene.json", |s| s["revision"] = json!(1));
    repin(&mut files, "scene.json");
    assert!(matches!(Study::new(files), Err(e) if e.code == "REVISION_CONFLICT"));
    let mut files = fixture();
    change(&mut files, "scene.json", |s| {
        s["source_oi"] = json!({"api_key":"marker"})
    });
    repin(&mut files, "scene.json");
    assert!(
        matches!(Study::new(files), Err(e) if e.message.contains("credentials") && !e.message.contains("marker"))
    );
}

#[test]
fn rehashing_forged_checkpoints_cannot_supply_a_clock_inventory_or_verdict() {
    let mut study = Study::new(fixture()).unwrap();
    study.advance(3).unwrap();
    let files = archive::decode(&study.save().unwrap(), SCHEMA).unwrap();
    for path in [
        "/tick",
        "/accepted",
        "/study/scenarios/3/covered/end_storage_l",
        "/study/scenarios/0/daily/0/uncovered/evaporation_l",
        "/target/scenario",
        "/result",
    ] {
        let mut altered = files.clone();
        change(&mut altered, "run.json", |s| {
            *s.pointer_mut(path).unwrap() = json!(4)
        });
        let forged = archive::encode(altered, SCHEMA).unwrap();
        assert!(LiveCheckpoint::read(&forged, false).is_err(), "{path}");
    }
    let mut altered = files.clone();
    altered.remove("run.json");
    assert!(Study::from_files(&altered).is_err());
    let mut altered = files;
    change(&mut altered, "run.json", |s| s["tick"] = json!(u64::MAX));
    assert!(Study::from_files(&altered).is_err());
}

#[test]
fn only_live_hosts_offer_the_retention_operation() {
    use forma_core::capabilities::Host;
    for host in [Host::Native(Some("4.1.0")), Host::Wasm] {
        assert_eq!(
            host.report(None)["operations"]["eco.retention"]["available"],
            true
        );
    }
    for host in [Host::Native(None), Host::Http(true), Host::Advisory] {
        assert_ne!(
            host.report(None)["operations"]["eco.retention"]["available"],
            true
        );
    }
}
