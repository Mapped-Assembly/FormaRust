use forma_core::html::export_replay_html;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

fn recording() -> Value {
    let entity = json!({"id":"part","verdict":"failed","details":{"stock":"held"},
        "samples":[{"time":0,"value":12,"label":"start"},{"time":1,"value":14,"label":"stall"}]});
    json!({
        "schema":"forma.recording/1","revision":"a".repeat(40),"service_sha256":"b".repeat(64),
        "projects":[{"id":"test","title":"</script><script>fake()</script>","scope":"synthetic",
        "measure":"position","unit":"mm","clock_unit":"s","trials":[
            {"id":"a","title":"A","summary":"first","entities":[entity]},
            {"id":"b","title":"B","summary":"second","entities":[entity]}
        ]}]
    })
}

fn seal(data: &Value) -> (Vec<u8>, String) {
    let bytes = serde_json::to_vec(data).unwrap();
    let sha = format!("{:x}", Sha256::digest(&bytes));
    (bytes, sha)
}

#[test]
fn replay_is_data_only_and_bound_to_the_installed_run() {
    let mut data = recording();
    let (bytes, sha) = seal(&data);
    let service = "b".repeat(64);
    let (html, manifest) = export_replay_html(&bytes, &sha, &service).unwrap();
    assert_eq!(
        manifest["modes"],
        json!({"live":0,"agent":0,"recorded_replay":1})
    );
    let capabilities = &manifest["capabilities"];
    assert_eq!(capabilities["schema"], "forma.html-capabilities/1");
    assert_eq!(capabilities["modes"], manifest["modes"]);
    assert_eq!(capabilities["checkpoint"], Value::Null);
    assert_eq!(
        capabilities["provenance"],
        json!({"recorded_replay":"committed_recording"})
    );
    assert_eq!(
        capabilities["seed"],
        json!({"applicable":false,"value":null})
    );
    assert_eq!(capabilities["requires"].as_object().unwrap().len(), 1);
    assert!(!capabilities["requires"]["recorded_replay"]
        .as_array()
        .unwrap()
        .iter()
        .any(|feature| feature == "WebAssembly" || feature == "Worker"));
    assert_eq!(manifest["record_sha256"], sha);
    assert!(html.contains("id=\"record\"") && !html.contains("fake()"));
    assert_eq!(html, export_replay_html(&bytes, &sha, &service).unwrap().0);
    assert!(export_replay_html(&bytes, &sha, &"c".repeat(64)).is_err());
    data["projects"][0]["trials"][0]["entities"][0]["verdict"] = json!("verified");
    assert!(export_replay_html(&seal(&data).0, &sha, &service).is_err());
}

#[test]
fn malformed_comparisons_fail_even_with_a_matching_digest() {
    for (pointer, value) in [
        ("/revision", json!("pending")),
        ("/projects/0/trials/1/id", json!("a")),
        ("/projects/0/trials/1/entities/0/id", json!("unrelated")),
        ("/projects/0/trials/0/entities/0/details", json!({})),
        ("/projects/0/trials/0/entities/0/samples", json!([])),
        ("/projects/0/trials/0/entities/0/samples/1/time", json!(0)),
        ("/projects/0/trials/0/entities/0/verdict", json!(" ")),
        (
            "/projects/0/trials/0/entities/0/samples/1/value",
            Value::Null,
        ),
    ] {
        let mut data = recording();
        *data.pointer_mut(pointer).unwrap() = value;
        let (bytes, sha) = seal(&data);
        assert!(
            export_replay_html(&bytes, &sha, &"b".repeat(64)).is_err(),
            "{pointer}"
        );
    }
    let mut data = recording();
    data["live"] = json!(true);
    let (bytes, sha) = seal(&data);
    assert!(export_replay_html(&bytes, &sha, &"b".repeat(64)).is_err());
}

#[test]
fn task_exports_never_claim_an_agent_or_embedded_replay() {
    let fixture =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/runtime-slide");
    let files = [
        "configuration.json",
        "machine-package.json",
        "task.json",
        "model.xml",
    ]
    .into_iter()
    .map(|name| (name.to_owned(), std::fs::read(fixture.join(name)).unwrap()))
    .collect();
    let runtime = json!({"forma_revision":"a".repeat(40), "native_mujoco":"4.1.0",
        "wasm_mujoco_package":"4.1.0","wasm_sha256":"b".repeat(64)});
    let task = forma_core::html::live_manifest(&files, &runtime, &[]).unwrap();
    let caps = &task["capabilities"];
    assert_eq!(caps["schema"], "forma.html-capabilities/1");
    assert_eq!(
        caps["modes"],
        json!({"live":1,"agent":0,"recorded_replay":0})
    );
    assert_eq!(
        caps["checkpoint"]["profiles"],
        json!(["forma.execution.dwell/2"])
    );
    assert_eq!(caps["provenance"], json!({"live":"simulated"}));
    assert_eq!(caps["seed"]["applicable"], false);
    assert_eq!(caps["requires"].as_object().unwrap().len(), 1);
}
