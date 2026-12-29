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
